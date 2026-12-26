use erpx_organization_server::public::organization_nodes::*;
use erpx_organization_server::public::position::{PositionManagerGrant, PositionRosterPosition};
use erpx_platform_shared_server::public::{CompanyId, FailureKind, HoldingId, RecordId, UserId};
use serde_json::{Value, json};

fn input(value: serde_json::Value) -> NodeChangeInput {
    NodeChangeInput::parse(&value).unwrap()
}

fn actor(
    user: &str,
    scope: OrganizationScopeKind,
    branch: Option<&str>,
    department: Option<&str>,
    permissions: &[&str],
) -> OrganizationActor {
    OrganizationActor {
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        user_id: UserId::new(user).unwrap(),
        assignment_id: erpx_platform_shared_server::public::AssignmentId::new("assignment").unwrap(),
        role: "custom_organization".into(),
        branch_id: branch.map(|id| RecordId::new(id).unwrap()),
        department_id: department.map(|id| RecordId::new(id).unwrap()),
        scope_kind: scope,
        assignment_scope_kind: scope,
        permissions: permissions.iter().map(|value| (*value).into()).collect(),
        authority: None,
    }
}

fn create_branch() -> serde_json::Value {
    json!({
        "action": "create",
        "kind": "branch",
        "slug": "north",
        "displayName": "Northern branch",
        "branchId": null,
        "targetNodeId": null,
        "expectedNodeVersion": null,
        "expectedVersion": 0,
        "reason": "Open the approved northern operation"
    })
}

fn create_department() -> serde_json::Value {
    json!({
        "action": "create",
        "kind": "department",
        "slug": "service-team",
        "displayName": "Service",
        "branchId": "branch",
        "targetNodeId": null,
        "expectedNodeVersion": null,
        "expectedVersion": 0,
        "reason": "Create the reviewed service team"
    })
}

fn relocate() -> serde_json::Value {
    json!({
        "action": "relocate",
        "kind": "department",
        "slug": null,
        "displayName": "Service",
        "branchId": "destination",
        "targetNodeId": "department",
        "expectedNodeVersion": 1,
        "expectedVersion": 0,
        "reason": "Move the team to its operating branch",
        "previewSnapshot": "a".repeat(64)
    })
}

#[test]
fn parses_the_retained_node_change_input_and_rejects_reserved_or_malformed_values() {
    let parsed = input(create_branch());
    assert_eq!(parsed.action, NodeChangeAction::Create);
    assert_eq!(parsed.kind, NodeLifecycleKind::Branch);
    assert_eq!(parsed.slug.as_deref(), Some("north"));
    assert!(parsed.validate_structure().is_ok());

    let reserved = json!({"action":"create","kind":"branch","slug":"finance","displayName":"Proxy","expectedVersion":0,"reason":"Shadow a product"});
    assert_eq!(
        NodeChangeInput::parse(&reserved).unwrap_err().code,
        "VALIDATION_FAILED"
    );
    let bad_slug = json!({"action":"create","kind":"branch","slug":"North_Branch","displayName":"Capital","expectedVersion":0,"reason":"Invalid code"});
    assert_eq!(
        NodeChangeInput::parse(&bad_slug).unwrap_err().code,
        "VALIDATION_FAILED"
    );
    let short_reason = json!({"action":"create","kind":"branch","slug":"north","displayName":"North","expectedVersion":0,"reason":"a"});
    assert_eq!(
        NodeChangeInput::parse(&short_reason).unwrap_err().code,
        "VALIDATION_FAILED"
    );
    let uppercase_preview = json!({"action":"relocate","kind":"department","targetNodeId":"department","branchId":"destination","displayName":"Service","expectedNodeVersion":1,"expectedVersion":0,"reason":"Move it","previewSnapshot":"A".repeat(64)});
    assert_eq!(
        NodeChangeInput::parse(&uppercase_preview).unwrap_err().code,
        "VALIDATION_FAILED"
    );
}

#[test]
fn create_and_lifecycle_structure_keep_branch_and_department_placement_exact() {
    let mut created = input(create_branch());
    created.target_node_id = Some(RecordId::new("existing").unwrap());
    assert_eq!(
        created.validate_structure().unwrap_err().code,
        "NEW_NODE_INVALID"
    );
    let mut no_slug = input(create_branch());
    no_slug.slug = None;
    assert_eq!(no_slug.validate_structure().unwrap_err().code, "SLUG_REQUIRED");
    let branch_parent = json!({"action":"create","kind":"branch","slug":"north","displayName":"North","branchId":"branch","expectedVersion":0,"reason":"Invalid parent"});
    assert_eq!(
        input(branch_parent).validate_structure().unwrap_err().code,
        "BRANCH_PARENT_INVALID"
    );
    let department_without_branch = json!({"action":"create","kind":"department","slug":"service-team","displayName":"Service","branchId":null,"expectedVersion":0,"reason":"Invalid placement"});
    assert_eq!(
        input(department_without_branch).validate_structure().unwrap_err().code,
        "DEPARTMENT_BRANCH_REQUIRED"
    );
    let mut renamed = input(json!({"action":"rename","kind":"department","targetNodeId":"department","branchId":"branch","displayName":"Service","expectedNodeVersion":1,"expectedVersion":0,"reason":"Rename the unit"}));
    renamed.expected_node_version = None;
    assert_eq!(
        renamed.validate_structure().unwrap_err().code,
        "NODE_VERSION_REQUIRED"
    );
}

#[test]
fn target_facts_refuse_stale_wrong_placement_and_unsafe_lifecycle_actions() {
    let input = input(json!({"action":"rename","kind":"department","targetNodeId":"department","branchId":"branch","displayName":"Service","expectedNodeVersion":1,"expectedVersion":0,"reason":"Rename the unit"}));
    let facts = NodeFacts {
        id_kind: NodeLifecycleKind::Department,
        branch_id: Some(RecordId::new("branch").unwrap()),
        status: NodeStatus::Active,
        hierarchy_revision: 1,
    };
    assert!(
        validate_target_facts(
            &input,
            Some(facts.clone()),
            true,
            Some(&RecordId::new("branch").unwrap())
        )
        .is_ok()
    );
    assert_eq!(
        validate_target_facts(&input, Some(facts.clone()), true, Some(&RecordId::new("other").unwrap()))
            .unwrap_err()
            .code,
        "NODE_PLACEMENT_CHANGED"
    );
    let mut suspended = input.clone();
    suspended.action = NodeChangeAction::Suspend;
    assert_eq!(
        validate_target_facts(&suspended, Some(NodeFacts { status: NodeStatus::Suspended, ..facts.clone() }), true, Some(&RecordId::new("branch").unwrap()))
            .unwrap_err()
            .code,
        "NODE_STATE_CHANGED"
    );
    let mut reactivate = input.clone();
    reactivate.action = NodeChangeAction::Reactivate;
    assert_eq!(
        validate_target_facts(&reactivate, Some(facts.clone()), true, Some(&RecordId::new("branch").unwrap()))
            .unwrap_err()
            .code,
        "NODE_STATE_CHANGED"
    );
    let mut absorbed_suspended = input.clone();
    absorbed_suspended.action = NodeChangeAction::Reactivate;
    assert!(
        validate_target_facts(&absorbed_suspended, Some(NodeFacts { status: NodeStatus::Archived, ..facts.clone() }), true, Some(&RecordId::new("branch").unwrap()))
            .is_ok()
    );
    let mut relocate = input.clone();
    relocate.action = NodeChangeAction::Relocate;
    relocate.target_node_id = Some(RecordId::new("department").unwrap());
    relocate.expected_node_version = Some(1);
    relocate.branch_id = Some(RecordId::new("destination").unwrap());
    assert!(
        validate_target_facts(&relocate, Some(facts.clone()), true, Some(&RecordId::new("destination").unwrap()))
            .is_ok()
    );
    let moved = NodeFacts {
        branch_id: Some(RecordId::new("destination").unwrap()),
        ..facts.clone()
    };
    assert_eq!(
        validate_target_facts(&relocate, Some(moved.clone()), true, Some(&RecordId::new("destination").unwrap()))
            .unwrap_err()
            .code,
        "RELOCATION_UNCHANGED"
    );
    let stale = NodeFacts {
        branch_id: Some(RecordId::new("branch").unwrap()),
        hierarchy_revision: 2,
        ..facts.clone()
    };
    assert_eq!(
        validate_target_facts(&relocate, Some(stale), true, Some(&RecordId::new("destination").unwrap()))
            .unwrap_err()
            .code,
        "NODE_VERSION_CHANGED"
    );
    let mut branch_relocation = relocate.clone();
    branch_relocation.kind = NodeLifecycleKind::Branch;
    branch_relocation.branch_id = None;
    assert_eq!(
        validate_target_facts(&branch_relocation, Some(NodeFacts { id_kind: NodeLifecycleKind::Branch, ..facts.clone() }), true, None)
            .unwrap_err()
            .code,
        "RELOCATION_REQUIRES_DEPARTMENT"
    );
}

#[test]
fn relocation_fences_and_impact_refuse_children_slug_conflicts_and_live_dependencies() {
    assert_eq!(
        validate_relocation_children(true).unwrap_err().code,
        "RELOCATION_HAS_CHILDREN"
    );
    assert!(validate_relocation_children(false).is_ok());
    assert_eq!(
        validate_relocation_slug_conflict(true).unwrap_err().code,
        "RELOCATION_SLUG_CONFLICT"
    );
    assert!(validate_relocation_slug_conflict(false).is_ok());
    assert_eq!(
        validate_reserved_draft(true).unwrap_err().code,
        "ORGANIZATION_DRAFT_RESERVED"
    );
    assert_eq!(
        validate_preview_snapshot(Some(&"b".repeat(64)), &"a".repeat(64))
            .unwrap_err()
            .code,
        "ORGANIZATION_RELOCATION_CHANGED"
    );
    assert!(validate_preview_snapshot(None, &"a".repeat(64)).is_ok());
    assert_eq!(
        validate_lifecycle_impact(NodeChangeAction::Suspend, NodeImpact { staff: 1, ..NodeImpact::default() })
            .unwrap_err()
            .code,
        "ORGANIZATION_NODE_IN_USE"
    );
    assert!(validate_lifecycle_impact(NodeChangeAction::Rename, NodeImpact { staff: 1, ..NodeImpact::default() }).is_ok());
    assert!(validate_lifecycle_impact(NodeChangeAction::Archive, NodeImpact::default()).is_ok());
}

#[test]
fn independent_review_requires_another_fresh_company_authority_and_exact_version() {
    let requester = UserId::new("requester").unwrap();
    let reviewer = actor(
        "reviewer",
        OrganizationScopeKind::Holding,
        None,
        None,
        &["organization.manage"],
    );
    assert!(
        validate_review_state(
            &requester,
            None,
            &reviewer,
            NodeChangeState::Submitted,
            1,
            1,
            true
        )
        .is_ok()
    );
    assert_eq!(
        validate_review_state(
            &requester,
            None,
            &reviewer,
            NodeChangeState::Submitted,
            2,
            1,
            true
        )
        .unwrap_err()
        .code,
        "STALE_VERSION"
    );
    assert_eq!(
        validate_review_state(
            &requester,
            None,
            &reviewer,
            NodeChangeState::Draft,
            1,
            1,
            true
        )
        .unwrap_err()
        .code,
        "CHANGE_NOT_SUBMITTED"
    );
    assert_eq!(
        validate_review_state(
            &reviewer.user_id,
            None,
            &reviewer,
            NodeChangeState::Submitted,
            1,
            1,
            true
        )
        .unwrap_err()
        .code,
        "INDEPENDENT_REVIEW_REQUIRED"
    );
    assert_eq!(
        validate_review_state(
            &requester,
            None,
            &reviewer,
            NodeChangeState::Submitted,
            1,
            1,
            false
        )
        .unwrap_err()
        .code,
        "INDEPENDENT_REVIEW_REQUIRED"
    );
    assert_eq!(
        validate_change_owner(&requester, &reviewer).unwrap_err().code,
        "CHANGE_OWNER_REQUIRED"
    );
    assert_eq!(
        validate_editable(NodeChangeState::Submitted).unwrap_err().code,
        "CHANGE_LOCKED"
    );
    assert_eq!(
        validate_cancellable(NodeChangeState::Submitted, 2, 1).unwrap_err().code,
        "CONFLICT"
    );
    assert!(validate_cancellable(NodeChangeState::Submitted, 1, 1).is_ok());
}

#[test]
fn attachment_proof_stays_explicitly_unavailable_until_a_native_binding_port_exists() {
    let with_proof = NodeDecisionInput::parse(&json!({
        "expectedVersion": 1,
        "decision": "approve",
        "reason": "Reviewed the permit proof",
        "attachmentSetIds": ["proof-set"]
    }))
    .unwrap();
    let error = with_proof.require_unbound_proof().unwrap_err();
    assert_eq!(error.code, "ORGANIZATION_ATTACHMENT_BINDING_UNAVAILABLE");
    assert_eq!(error.kind, FailureKind::Unavailable);
    let without_proof = NodeDecisionInput::parse(&json!({
        "expectedVersion": 1,
        "decision": "reject",
        "reason": "Return for correction"
    }))
    .unwrap();
    assert!(without_proof.require_unbound_proof().is_ok());
}

#[test]
fn business_unit_scope_and_sharing_follow_the_current_placement() {
    let company = actor("owner", OrganizationScopeKind::Holding, None, None, &["organization.manage"]);
    assert_eq!(visible_node_scope(&company), VisibleNodeScope::Company);
    let branch = actor("branch", OrganizationScopeKind::Branch, Some("branch"), None, &[]);
    assert_eq!(
        visible_node_scope(&branch),
        VisibleNodeScope::Branch(Some(RecordId::new("branch").unwrap()))
    );
    let department = actor("department", OrganizationScopeKind::Department, Some("branch"), Some("department"), &[]);
    assert_eq!(
        visible_node_scope(&department),
        VisibleNodeScope::Department(Some(RecordId::new("department").unwrap()))
    );
    assert_eq!(
        channel_visible("company", "company", None, None),
        true
    );
    assert_eq!(
        channel_visible("branch", "branch", Some("branch"), None),
        true
    );
    assert_eq!(
        channel_visible("branch", "branch", Some("other"), None),
        false
    );
    assert_eq!(
        channel_visible("department", "department", Some("branch"), Some("department")),
        true
    );
    assert_eq!(
        channel_visible("department", "department", Some("branch"), Some("other")),
        false
    );
    assert_eq!(channel_visible("team", "team", None, None), false);
    let audience = ChannelAudience {
        active_person: true,
        active_single_engagement: true,
        active_assignment: true,
        kind_matches: true,
        placement_matches: true,
    };
    assert!(audience.visible());
    assert!(!ChannelAudience { active_assignment: false, ..audience }.visible());
    assert!(company.can_manage_units());
    assert!(!branch.can_manage_units());
    assert_eq!(branch.company_authority().unwrap_err().code, "COMPANY_AUTHORITY_REQUIRED");
}

#[test]
fn relocation_snapshot_json_keeps_the_retained_ordered_evidence() {
    let snapshot = RelocationSnapshot {
        engagements: vec![("engagement".into(), 3, "active".into())],
        positions: vec![("position".into(), 2)],
        assignments: vec![("assignment".into(), 4)],
        rules: vec![("rule".into(), 1)],
        head: Some((
            2,
            Some("head-position".into()),
            Some("person".into()),
            Some(1_700_000_000_000),
        )),
        legacy_head: Some((1, "person".into())),
        flow: Some(("flow".into(), 2, Some(r#"[{"kind": "person", "personId": "person"}]"#.into()))),
    };
    assert_eq!(
        relocation_snapshot_json(&snapshot),
        "{\"engagements\":[{\"id\":\"engagement\",\"version\":3,\"status\":\"active\"}],\"positions\":[{\"id\":\"position\",\"version\":2}],\"assignments\":[{\"id\":\"assignment\",\"version\":4}],\"rules\":[{\"id\":\"rule\",\"version\":1}],\"head\":{\"version\":2,\"position_id\":\"head-position\",\"person_id\":\"person\",\"effective_at\":1700000000000},\"legacyHead\":{\"version\":1,\"person_id\":\"person\"},\"flow\":{\"id\":\"flow\",\"version\":2,\"steps_json\":\"[{\\\"kind\\\": \\\"person\\\", \\\"personId\\\": \\\"person\\\"}]\"}}"
    );
}

fn roster_person(
    person_id: &str,
    branch_id: Option<&str>,
    position_id: Option<&str>,
    manager_person_id: Option<&str>,
    level_number: Option<i64>,
) -> WorkspacePerson {
    WorkspacePerson {
        person_id: person_id.into(),
        user_id: Some(format!("user-{person_id}")),
        legal_name: format!("Person {person_id}"),
        email: Some(format!("{person_id}@example.test")),
        engagement_id: format!("engagement-{person_id}"),
        engagement_version: 1,
        person_version: 1,
        company_id: "company".into(),
        branch_id: branch_id.map(str::to_owned),
        department_id: None,
        position_id: position_id.map(str::to_owned),
        manager_person_id: manager_person_id.map(str::to_owned),
        level_id: level_number.map(|_| "level".into()),
        level_number,
        level_name: level_number.map(|_| "Level".into()),
        status: "active".into(),
        person_status: "active".into(),
        start_date: "2026-01-01".into(),
        end_date: Some("2026-12-31".into()),
        job_title: "Staff".into(),
        issues: Vec::new(),
    }
}

#[test]
fn workspace_people_project_redaction_visibility_and_both_issue_kinds() {
    let ceo_position = PositionRosterPosition {
        id: "position-ceo".into(),
        company_id: "company".into(),
        branch_id: Some("branch".into()),
        department_id: None,
        title: "Chief".into(),
        level_id: "level-1".into(),
        level_number: 1,
        reports_to_position_id: None,
        requirements: Some(String::new()),
        is_ceo: 1,
        roster_required: 0,
        active: 1,
        version: 1,
    };
    let staff_position = PositionRosterPosition {
        id: "position-staff".into(),
        branch_id: Some("branch".into()),
        level_number: 2,
        reports_to_position_id: Some("position-ceo".into()),
        is_ceo: 0,
        ..ceo_position.clone()
    };
    let manager = roster_person("manager", Some("branch"), Some("position-ceo"), None, Some(1));
    let report = roster_person(
        "report",
        Some("branch"),
        Some("position-staff"),
        Some("manager"),
        Some(2),
    );
    let elsewhere = roster_person("elsewhere", Some("other"), Some("position-staff"), None, Some(2));
    let people = vec![manager, report, elsewhere];

    // No HR details and no People Manager grant for the manager: both
    // people in the branch window are redacted, the manager picks up the
    // manager-grant issue, and the other-branch person is out of window.
    let projected = project_workspace_people(WorkspacePeopleRequest {
        people: people.clone(),
        positions: &[ceo_position.clone(), staff_position.clone()],
        grants: &[],
        can_manage: true,
        can_read_hr_details: false,
        branch_id: Some("branch"),
        department_id: None,
        today: "2026-06-01",
    });
    assert_eq!(projected.len(), 2);
    assert!(projected.iter().all(|person| person.email.is_none()
        && person.start_date.is_empty()
        && person.end_date.is_none()));
    let manager_row = projected.iter().find(|person| person.person_id == "manager").unwrap();
    assert!(manager_row
        .issues
        .iter()
        .any(|issue| issue.contains("People Manager access is missing")));
    let report_row = projected.iter().find(|person| person.person_id == "report").unwrap();
    assert!(report_row.issues.is_empty(), "issues: {:?}", report_row.issues);

    // A holding-scoped grant for the manager's user clears only that issue,
    // and HR-detail readers keep email and dates.
    let grants = vec![PositionManagerGrant {
        user_id: "user-manager".into(),
        scope_kind: "holding".into(),
        scope_node_id: None,
    }];
    let projected = project_workspace_people(WorkspacePeopleRequest {
        people,
        positions: &[ceo_position, staff_position],
        grants: &grants,
        can_manage: true,
        can_read_hr_details: true,
        branch_id: None,
        department_id: None,
        today: "2026-06-01",
    });
    assert_eq!(projected.len(), 3);
    let manager_row = projected.iter().find(|person| person.person_id == "manager").unwrap();
    assert!(manager_row.issues.is_empty());
    assert_eq!(manager_row.email.as_deref(), Some("manager@example.test"));
    assert_eq!(manager_row.start_date, "2026-01-01");
}

#[test]
fn workspace_serializes_the_retained_overview_extension_fields() {
    let workspace = OrganizationWorkspace {
        nodes: Vec::new(),
        positions: Vec::new(),
        levels: Vec::new(),
        templates: Vec::new(),
        node_changes: Vec::new(),
        change_queue: ChangeQueue {
            record_id: None,
            state: "open".into(),
            query: String::new(),
            page: 1,
            page_size: 20,
            total: 0,
            pages: 1,
        },
        authorized_channel_nodes: Vec::new(),
        channels: Vec::new(),
        actor_id: "user".into(),
        can_manage: true,
        can_manage_units: true,
        can_manage_spending: true,
        people: Vec::new(),
        defaults: WorkspaceDefaults {
            pay: vec![WorkspacePayDefault {
                position_id: "position".into(),
                version: 1,
                pay_group_id: "group".into(),
                currency: "THB".into(),
                monthly_amount_minor: 100,
                pay_group_name: "Monthly".into(),
            }],
            leave: vec![WorkspaceLeaveDefault {
                level_id: "level".into(),
                version: 2,
                policy_version_id: "policy".into(),
                name: "Standard".into(),
                effective_from: "2026-01-01".into(),
                annual_days: Some(7.0),
                sick_days: None,
            }],
        },
        monthly_pay_groups: vec![WorkspaceMonthlyPayGroup {
            id: "group".into(),
            name: "Monthly".into(),
            currency: "THB".into(),
        }],
        spending_template: None,
    };
    let value: Value = serde_json::to_value(&workspace).unwrap();
    assert_eq!(value["people"], json!([]));
    assert_eq!(value["defaults"]["pay"][0]["pay_group_name"], "Monthly");
    assert_eq!(value["defaults"]["pay"][0]["monthly_amount_minor"], 100);
    assert_eq!(value["defaults"]["leave"][0]["annual_days"], 7.0);
    assert_eq!(value["defaults"]["leave"][0]["sick_days"], Value::Null);
    assert_eq!(value["monthlyPayGroups"][0]["name"], "Monthly");
    assert_eq!(value["spendingTemplate"], Value::Null);
}
