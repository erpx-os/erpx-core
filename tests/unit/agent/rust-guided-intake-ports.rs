//! Public Agent guided-intake port surface: statement shapes and snapshot wire
//! contracts consumed by the Operations orchestration.
use erpx_agent_server::public::guided_intake_ports::*;
use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};
use erpx_workflow_server::public::commands::{CommandActor, CommandField};
use serde_json::{Value, json};

fn actor() -> GuidedIntakeActor {
    GuidedIntakeActor::new("company", "user", "actor-assignment")
}

fn governance() -> erpx_agent_server::public::governance::AssistantGovernance {
    use erpx_agent_server::public::governance::AssistantPolicy;
    erpx_agent_server::public::governance::AssistantGovernance {
        session_id: "session".to_owned(),
        policy: AssistantPolicy {
            assignment_id: None,
            assignment_version: None,
            agent_version_id: None,
            agent_version_revision: None,
            catalog_version: None,
            pool_id: None,
            pool_version: None,
            prompt: None,
            allowed_sources: vec!["/".to_owned()],
        },
    }
}

#[test]
fn public_manual_guard_sequence_is_stable() {
    let statements = assistant_governance_guards_plan(&actor(), "key", "/home", &governance());
    let labels: Vec<_> = statements.iter().map(|statement| statement.label).collect();
    assert_eq!(labels, ["", "private-session", "agent-default"]);
    assert_eq!(statements[0].kind, GuidedIntakeStatementKind::Lock);
    assert_eq!(
        statements[0].sql,
        "SELECT session_id FROM ai_private_session_controls WHERE session_id=$1 FOR SHARE"
    );
    assert_eq!(
        statements[2].values,
        vec![json!("company"), json!("/home"), json!("user")]
    );
}

#[test]
fn object_safe_owner_bundle_is_send_and_sync() {
    fn assert_object_safe<T: GuidedIntakeOwnerPorts + Send + Sync>() {}
    assert_object_safe::<PgGuidedIntakeOwner>();
    let owner: &dyn GuidedIntakeOwnerPorts = &PgGuidedIntakeOwner;
    let _ = owner;
    assert_eq!(
        assistant_rate_guard_plan("key", "company", 1_000).label,
        "assistant-rate"
    );
}

#[test]
fn actor_from_agent_preserves_the_authority_scope() {
    let command = CommandActor {
        user_id: UserId::new("user").unwrap(),
        assignment_id: AssignmentId::new("assignment").unwrap(),
        role: "holding_owner".to_owned(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: CommandField::Value("branch".to_owned()),
        department_id: CommandField::Null,
        authority: CommandField::Omitted,
        iam: CommandField::Omitted,
        assignment_scope_kind: "holding".to_owned(),
        assignment_scope_node_id: None,
    };
    let converted = GuidedIntakeActor::from_agent(
        &erpx_agent_server::public::governance::AgentActor::new("holding", command, vec![], vec![]),
    );
    assert_eq!(converted.company_id, "company");
    assert_eq!(converted.branch_id.as_deref(), Some("branch"));
    assert_eq!(converted.department_id, None);
}

#[test]
fn assistant_quota_guard4_keeps_the_full_predicate_and_bind_order() {
    use serde_json::json;

    let statement =
        assistant_quota_guard_plan("key:guard4", "company", 1_700_000_000_000, "2026-11");
    assert_eq!(statement.kind, GuidedIntakeStatementKind::Assertion);
    assert_eq!(statement.key, "key:guard4");
    assert_eq!(statement.label, "assistant-quota");
    assert_eq!(
        statement.sql,
        concat!(
            "(SELECT count(*) FROM (SELECT company_id,created_at FROM ai_workspace_turns ",
            "UNION ALL SELECT company_id,created_at FROM executive_generation_jobs ",
            "UNION ALL SELECT company_id,created_at FROM finance_ai_usage) ai_calls ",
            "WHERE company_id=$1 AND created_at>=$2)",
            "+(SELECT count(*) FROM social_ai_usage WHERE company_id=$3 AND month=$4)",
            "+(SELECT count(*) FROM expense_ai_usage WHERE company_id=$5 AND month=$6)",
            "+(SELECT count(*)::int count FROM request_ai_usage WHERE company_id=$7 AND month=$8)",
            "<COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=$9),100)"
        )
    );
    assert_eq!(
        statement.values,
        vec![
            json!("company"),
            json!(1_700_000_000_000i64),
            json!("company"),
            json!("2026-11"),
            json!("company"),
            json!("2026-11"),
            json!("company"),
            json!("2026-11"),
            json!("company"),
        ]
    );
}

#[test]
fn provider_snapshot_wire_shape_is_exact() {
    let snapshot = AiProviderSnapshot {
        company_id: "company".to_owned(),
        connection_id: Some("connection".to_owned()),
        revision: 4,
        settings_version: 5,
        model: "model".to_owned(),
        kind: AiProviderKind::Text,
        funding_source: AiProviderFunding::Byok,
        deployment_digest: None,
    };
    let value: Value = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(
        value,
        json!({
            "companyId": "company",
            "connectionId": "connection",
            "revision": 4,
            "settingsVersion": 5,
            "model": "model",
            "kind": "text",
            "fundingSource": "byok",
        })
    );
}
