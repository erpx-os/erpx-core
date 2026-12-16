//! Public-surface checks for the Operations Field-branch routing
//! decisions and read validation/merge (successors of the TS
//! `field-command-owner` probes and `operations-work-model`
//! validators used by the retained operations route).
use erpx_operations_server::public::field_policy::field_create_is_native;
use erpx_operations_server::public::operations_commands::{
    ChangeExceptionCommand, DraftPolicyCommand, OpenExceptionCommand, ReviewPolicyCommand,
    SourceCommandReference,
};
use erpx_operations_server::public::operations_http::OperationsHttpCommand;
use erpx_operations_server::public::queue_read::{
    merge_field_operations_detail, valid_field_operations_detail_read,
    valid_field_operations_workspace,
};
use erpx_platform_shared_server::public::record_source_contract::SourceKind;

#[test]
fn create_decision_mirrors_ts_route_branches() {
    let field_kinds = serde_json::json!(["support_ticket", "field_service_order"]);
    assert!(field_create_is_native("policy", Some(&field_kinds), None));
    assert!(!field_create_is_native(
        "policy",
        Some(&serde_json::json!(["support_ticket"])),
        None
    ));
    assert!(!field_create_is_native("policy", Some(&serde_json::json!("field_service_order")), None));
    assert!(!field_create_is_native("policy", None, Some("field_service_order")));
    assert!(field_create_is_native("exception", None, Some("field_service_order")));
    assert!(!field_create_is_native("exception", None, Some("support_ticket")));
    assert!(!field_create_is_native("bogus", Some(&field_kinds), Some("field_service_order")));
}

#[test]
fn http_command_helpers_classify_candidates_and_records() {
    let open = OperationsHttpCommand::OpenException(OpenExceptionCommand {
        source: SourceCommandReference {
            kind: SourceKind::FieldServiceOrder,
            id: "order-1".into(),
            version: 2,
        },
        policy_id: "policy-1".into(),
        policy_version: 1,
        title: "Blocked visit".into(),
        issue: "Crew unavailable".into(),
        priority: "normal".into(),
        owner_id: "user-1".into(),
    });
    assert!(open.field_create_candidate());
    assert_eq!(open.record_id(), None);
    let draft = OperationsHttpCommand::DraftPolicy(DraftPolicyCommand {
        area: "field".into(),
        name: "Field queue".into(),
        source_kinds: vec![SourceKind::SupportTicket, SourceKind::FieldServiceOrder],
        target_minutes: 60,
    });
    assert!(draft.field_create_candidate());
    let generic_draft = OperationsHttpCommand::DraftPolicy(DraftPolicyCommand {
        source_kinds: vec![SourceKind::SupportTicket],
        ..DraftPolicyCommand {
            area: "field".into(),
            name: "Field queue".into(),
            source_kinds: vec![],
            target_minutes: 60,
        }
    });
    assert!(!generic_draft.field_create_candidate());
    let change = OperationsHttpCommand::ChangeException(ChangeExceptionCommand {
        id: "exc-1".into(),
        action: "assign".into(),
        expected_version: 3,
        reason: "Reassigning".into(),
        owner_id: Some("user-2".into()),
        escalation_owner_id: None,
        resolution: None,
        priority: None,
    });
    assert!(!change.field_create_candidate());
    assert_eq!(change.record_id(), Some("exc-1"));
    let review = OperationsHttpCommand::ReviewPolicy(ReviewPolicyCommand {
        id: "policy-1".into(),
        action: "publish".into(),
        expected_version: 1,
        reason: "Approved".into(),
    });
    assert_eq!(review.record_id(), Some("policy-1"));
}

fn field_exception() -> serde_json::Value {
    serde_json::json!({
        "id": "exc-1", "company_id": "company", "branch_id": null, "department_id": null,
        "area": "field", "source_kind": "field_service_order", "source_id": "order-1",
        "source_version": 2, "source_reference_json": "{}", "policy_id": "policy-1",
        "policy_snapshot_json": "{}", "title": "Blocked", "issue": "Crew unavailable",
        "priority": "normal", "status": "open", "owner_id": "user-1",
        "escalation_owner_id": null, "resolution": null, "created_by": "user-1",
        "resolved_by": null, "reviewed_by": null, "version": 3,
        "created_at": 10, "updated_at": 20, "due_at": 30,
        "source": {"kind": "field_service_order", "id": "order-1", "version": 2,
                   "title": "Order", "status": "open", "companyId": "company",
                   "branchId": null, "departmentId": null, "href": "/field-service/order-1",
                   "label": "Field service order"}
    })
}

fn workspace() -> serde_json::Value {
    serde_json::json!({
        "exceptions": [field_exception()],
        "policies": [{"id": "policy-1", "company_id": "company", "version": 1,
                      "source_kinds_json": "[\"field_service_order\"]"}],
        "people": [{"id": "user-1", "name": "Nora"}],
        "actorId": "user-1", "canWrite": true, "canReview": false,
        "summary": {"active": 1, "awaitingReview": 0, "escalated": 0, "overdue": 0, "byArea": {"field": 1}}
    })
}

fn detail_record() -> serde_json::Value {
    let mut exception = field_exception();
    let source = exception.get("source").cloned().unwrap();
    exception.as_object_mut().unwrap().remove("source");
    serde_json::json!({
        "row": exception, "source": source,
        "history": [{"id": "event-1", "exception_id": "exc-1", "version": 1,
                     "action": "open", "reason": "Crew unavailable"}],
        "canWrite": true, "canReview": true
    })
}

#[test]
fn validators_accept_wellformed_field_reads() {
    assert!(valid_field_operations_workspace(&workspace(), "company"));
    assert!(valid_field_operations_detail_read(&detail_record(), "company", "exc-1"));
}

#[test]
fn validators_reject_foreign_or_misshaped_reads() {
    assert!(!valid_field_operations_workspace(&workspace(), "other-company"));
    let mut bad = workspace();
    bad["summary"]["active"] = serde_json::json!(-1);
    assert!(!valid_field_operations_workspace(&bad, "company"));
    let mut bad = detail_record();
    bad["row"]["source_kind"] = serde_json::json!("support_ticket");
    assert!(!valid_field_operations_detail_read(&bad, "company", "exc-1"));
    assert!(!valid_field_operations_detail_read(&detail_record(), "company", "exc-2"));
}

#[test]
fn merge_combines_workspace_with_validated_detail() {
    let merged = merge_field_operations_detail(&workspace(), &detail_record(), "company", "exc-1")
        .expect("valid reads merge");
    assert_eq!(merged["row"]["id"], "exc-1");
    assert_eq!(merged["row"]["source"]["kind"], "field_service_order");
    assert_eq!(merged["history"][0]["id"], "event-1");
    assert_eq!(merged["canWrite"], true);
    assert_eq!(merged["canReview"], true);
    assert_eq!(merged["actorId"], "user-1");
    assert!(merge_field_operations_detail(&workspace(), &detail_record(), "other", "exc-1").is_none());
}
