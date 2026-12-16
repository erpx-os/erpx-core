//! Worker-startup twin contract tests (r16w26).
//!
//! Owner facts: both public routers construct from exact per-Holding
//! targets and reject empty/duplicate target sets; the fixed
//! per-consumer policy (capabilities, tables, kinds, markers, error
//! prefix, releases) matches the retained TS `workerStartupSourcePolicy`
//! for learn and projects; the Pg caller-tx backend type and its
//! holding-state arm type are exported for composition to bind.
use erpx_people_payroll_server::public::native_r3_learning_worker_startup as learn;
use erpx_people_payroll_server::public::native_r3_project_worker_startup as project;
use serde_json::{Value, json};
use std::sync::Arc;

struct FakeLearnEngine;

impl learn::LearningWorkerStartupEnginePort for FakeLearnEngine {
    fn workspace<'a>(
        &'a self,
        _: &'a learn::LearningWorkerStartupActor,
        _: &'a learn::LearningWorkerStartupSelection,
    ) -> learn::LearningWorkerStartupFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn accounts<'a>(
        &'a self,
        _: &'a learn::LearningWorkerStartupActor,
        _: &'a str,
    ) -> learn::LearningWorkerStartupFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn prepare<'a>(
        &'a self,
        _: &'a learn::LearningWorkerStartupActor,
        _: &'a Value,
        _: &'a str,
    ) -> learn::LearningWorkerStartupFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn preview<'a>(
        &'a self,
        _: &'a learn::LearningWorkerStartupActor,
        _: &'a str,
        _: &'a Value,
    ) -> learn::LearningWorkerStartupFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn submit<'a>(
        &'a self,
        _: &'a learn::LearningWorkerStartupActor,
        _: &'a str,
        _: &'a Value,
        _: &'a str,
    ) -> learn::LearningWorkerStartupFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn cancel<'a>(
        &'a self,
        _: &'a learn::LearningWorkerStartupActor,
        _: &'a str,
        _: &'a str,
        _: &'a Value,
        _: &'a str,
    ) -> learn::LearningWorkerStartupFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
}

struct FakeLearnWrites;

impl learn::LearningWorkerStartupStorePort for FakeLearnWrites {
    fn execute<'a>(
        &'a self,
        _: &'a str,
        _: &'a [Value],
    ) -> learn::LearningWorkerStartupFuture<'a, u64> {
        Box::pin(async { Ok(1) })
    }
}

struct FakeProjectEngine;

impl project::WorkerStartupEnginePort for FakeProjectEngine {
    fn workspace<'a>(
        &'a self,
        _: &'a project::WorkerStartupActor,
        _: &'a project::WorkerStartupSelection,
    ) -> project::WorkerStartupFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn accounts<'a>(
        &'a self,
        _: &'a project::WorkerStartupActor,
        _: &'a str,
    ) -> project::WorkerStartupFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn prepare<'a>(
        &'a self,
        _: &'a project::WorkerStartupActor,
        _: &'a Value,
        _: &'a str,
    ) -> project::WorkerStartupFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn preview<'a>(
        &'a self,
        _: &'a project::WorkerStartupActor,
        _: &'a str,
        _: &'a Value,
    ) -> project::WorkerStartupFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn submit<'a>(
        &'a self,
        _: &'a project::WorkerStartupActor,
        _: &'a str,
        _: &'a Value,
        _: &'a str,
    ) -> project::WorkerStartupFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
    fn cancel<'a>(
        &'a self,
        _: &'a project::WorkerStartupActor,
        _: &'a str,
        _: &'a str,
        _: &'a Value,
        _: &'a str,
    ) -> project::WorkerStartupFuture<'a, Value> {
        Box::pin(async { Ok(json!({})) })
    }
}

struct FakeProjectWrites;

impl project::WorkerStartupStorePort for FakeProjectWrites {
    fn execute<'a>(&'a self, _: &'a str, _: &'a [Value]) -> project::WorkerStartupFuture<'a, u64> {
        Box::pin(async { Ok(1) })
    }
}

fn learn_ports() -> Arc<learn::LearningWorkerStartupPorts> {
    Arc::new(learn::LearningWorkerStartupPorts {
        engine: Arc::new(FakeLearnEngine),
        writes: Arc::new(FakeLearnWrites),
    })
}

fn learn_target() -> learn::LearningWorkerStartupTarget {
    learn::LearningWorkerStartupTarget {
        host: "acme.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.test".into(),
    }
}

fn project_ports() -> Arc<project::WorkerStartupPorts> {
    Arc::new(project::WorkerStartupPorts {
        engine: Arc::new(FakeProjectEngine),
        writes: Arc::new(FakeProjectWrites),
    })
}

fn project_target() -> project::WorkerStartupTarget {
    project::WorkerStartupTarget {
        host: "acme.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.test".into(),
    }
}

#[test]
fn both_twin_routers_construct_from_exact_targets() {
    assert!(learn::router_with_ports(vec![(learn_target(), learn_ports())]).is_ok());
    assert!(learn::router_with_ports(vec![]).is_err());
    assert!(
        learn::router_with_ports(vec![
            (learn_target(), learn_ports()),
            (learn_target(), learn_ports()),
        ])
        .is_err()
    );
    assert!(project::router_with_ports(vec![(project_target(), project_ports())]).is_ok());
    assert!(project::router_with_ports(vec![]).is_err());
    assert!(
        project::router_with_ports(vec![
            (project_target(), project_ports()),
            (project_target(), project_ports()),
        ])
        .is_err()
    );
}

#[test]
fn consumer_policy_matches_the_ts_source_policy() {
    let learn_policy = learn::ws_policy(learn::WsConsumer::Learn);
    assert_eq!(
        learn_policy.capabilities,
        ["learn.assignments", "people.learner-reference"]
    );
    assert_eq!(
        learn_policy.starter_table,
        "people_learning_worker_starters"
    );
    assert_eq!(
        learn_policy.placement_table,
        "people_learning_worker_placements"
    );
    assert_eq!(learn_policy.startup_kind, "learning-worker-startup");
    assert_eq!(learn_policy.placement_kind, "learning-worker-placement");
    assert_eq!(learn_policy.startup_marker, "_learningWorkerStartup");
    assert_eq!(learn_policy.placement_marker, "_learningWorkerPlacement");
    assert_eq!(learn_policy.error_prefix, "LEARNING_WORKER_");
    assert_eq!(
        learn::ws_releases(learn::WsConsumer::Learn),
        ["learning", "people_payroll"]
    );

    let project_policy = learn::ws_policy(learn::WsConsumer::Projects);
    assert_eq!(
        project_policy.capabilities,
        ["projects.wbs", "people.worker-reference"]
    );
    assert_eq!(
        project_policy.starter_table,
        "people_project_worker_starters"
    );
    assert_eq!(
        project_policy.placement_table,
        "people_project_worker_placements"
    );
    assert_eq!(project_policy.startup_kind, "project-worker-startup");
    assert_eq!(project_policy.placement_kind, "project-worker-placement");
    assert_eq!(project_policy.startup_marker, "_projectWorkerStartup");
    assert_eq!(project_policy.placement_marker, "_projectWorkerPlacement");
    assert_eq!(project_policy.error_prefix, "PROJECT_WORKER_");
    assert_eq!(
        learn::ws_releases(learn::WsConsumer::Projects),
        ["projects", "people_payroll"]
    );
}

#[test]
fn unit_registry_and_purchase_priming_match_the_ts_unit() {
    use erpx_commercial_server::public::purchases::PackageEnforcementMode;
    use erpx_platform_shared_server::public::CompanyId;

    let identity = learn::WsUnitIdentity {
        holding_id: "hold-1".into(),
        company_id: "co-1".into(),
        branch_id: None,
        department_id: None,
        user_id: "user-1".into(),
        assignment_id: "asg-1".into(),
        role: json!("hr"),
        authority: Value::Null,
        iam: json!({"personId": null}),
    };
    assert_eq!(
        identity.image(),
        r#"["hold-1","co-1",null,null,"user-1","asg-1","hr",null,{"personId":null}]"#
    );
    assert!(learn::require_company_hr_scope(&identity, false, "holding").is_ok());
    assert_eq!(
        learn::require_company_hr_scope(&identity, true, "holding")
            .unwrap_err()
            .code,
        "COMPANY_HR_REQUIRED"
    );

    let mut registry = learn::WsUnitRegistry::new();
    registry
        .register(identity.clone(), learn::WsConsumer::Learn)
        .unwrap();
    assert_eq!(
        registry
            .register(identity.clone(), learn::WsConsumer::Learn)
            .unwrap_err()
            .code,
        "PROJECT_WORKER_UNIT_MISMATCH"
    );
    let proof = json!({
        "kind": "learning-worker-startup", "companyId": "co-1",
        "accountId": "user-1", "personId": "person-1",
        "engagementId": "eng-1", "commandId": "key-1",
        "operation": "people.directory.create", "mode": "create",
        "resultVersion": 1
    });
    assert!(learn::ws_owned_eligible(
        &proof,
        "people.directory.create",
        "user-1",
        &identity.iam
    ));
    registry
        .set_binding(
            &identity,
            learn::WsNativeBinding {
                key: "key-1".into(),
                operation: "people.directory.create".into(),
                input: json!({"mode": "create"}),
                marker: "_learningWorkerStartup".into(),
                proof: proof.clone(),
            },
        )
        .unwrap();
    let marked = registry
        .mark_result(
            &identity,
            "key-1",
            "people.directory.create",
            json!({"id": "person-1", "version": 1}),
        )
        .unwrap();
    assert_eq!(marked["_learningWorkerStartup"], proof);

    assert_eq!(
        learn::ws_purchase_unit_key("uuid-1"),
        "project-worker:uuid-1"
    );
    assert_eq!(
        learn::ws_boundary_keys("project-worker:uuid-1"),
        [
            "project-worker:uuid-1:0".to_owned(),
            "project-worker:uuid-1:1".to_owned()
        ]
    );
    let boundaries = learn::ws_boundaries(
        PackageEnforcementMode::Enforced,
        learn::WsConsumer::Learn,
        CompanyId::new("co-1").unwrap(),
        learn::WsPurpose::NewWork,
        "project-worker:uuid-1",
    )
    .unwrap();
    assert_eq!(boundaries.len(), 2);
    assert_eq!(
        boundaries[0].as_ref().unwrap().key(),
        "project-worker:uuid-1:0"
    );
    assert_eq!(
        boundaries[1].as_ref().unwrap().key(),
        "project-worker:uuid-1:1"
    );
}

#[test]
fn pg_backend_holding_arm_types_are_exported() {
    let _backend = learn::PgWsBackend;
    let holding = learn::WsHoldingState::default();
    assert!(!holding.retained_selection);
    assert!(holding.person.is_none());
    assert!(holding.people.is_empty());
    assert!(holding.engagement.is_none());
    assert!(holding.engagements.is_empty());
    assert!(holding.managers.is_empty());
    assert!(holding.source.is_none());
    assert_eq!(holding.starter_count, 0);
    assert!(holding.placements.is_empty());
    assert!(!holding.marked);
    assert!(learn::SQL_WORKER_STARTER_INSERT.contains("people_learning_worker_starters"));
    assert!(learn::SQL_WORKER_PLACEMENT_INSERT.contains("people_learning_worker_placements"));
    assert!(project::SQL_WORKER_STARTER_INSERT.contains("people_project_worker_starters"));
    assert!(project::SQL_WORKER_PLACEMENT_INSERT.contains("people_project_worker_placements"));
}
