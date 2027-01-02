//! Native employee-request `requestAccess` use case.
//!
//! Byte-exact port of the retained visibility decision
//! (`application/employee-requests.ts` `requestAccess` over its
//! ports). Records owns the decision flow and the pure predicates
//! (`domain::request_access`); every database-bound sub-decision is
//! an injected port (`EmployeeRequestAccessPorts`), bound by
//! composition to the Organization department-step eligibility read,
//! the Workflow staff-step override facts, the Support service
//! membership/ownership and team-handler reads, and the People
//! Payroll spending/resource routes — Records reimplements none of
//! that SQL. `adapters::request_access::NoEmployeeRequestAccessPorts`
//! fails loud for an unbound composition.
use crate::domain::employee_request_work::EmployeeRequestWorkAccess;
use crate::domain::employee_request_work::EmployeeRequestWorkFacts;
use crate::domain::request_access::{
    EmployeeRequestAccessActor, RequestAccessHandlerFact, RequestAccessRouteFact,
    RequestAccessScope, StaffStepOverrideActor,
    StaffStepOverrideContext, has_workflow_permission, in_service_workspace, member_present,
    request_own, truthy_member,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::future::Future;

/// Binding-side sub-ports `requestAccess` reads, composed on the
/// caller's Holding connection. Denials that the retained job maps
/// to an empty queue (authorization refusals, missing authority
/// facts) must arrive as `Ok(false)`/`Ok(empty)`; only genuine
/// source failures are `Err`.
pub trait EmployeeRequestAccessPorts: Send {
    type Error: From<BusinessError> + Send;

    /// Organization `departmentStepEligible(company, user, snapshot)`.
    fn department_step_eligible(
        &mut self,
        company_id: &str,
        user_id: &str,
        snapshot: &Value,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    /// Workflow `canOverrideStaffStep(context, actor)`.
    fn can_override_staff_step(
        &mut self,
        context: &StaffStepOverrideContext,
        actor: &StaffStepOverrideActor,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    /// Support `serviceMember(scope, userId)`.
    fn service_member(
        &mut self,
        scope: &RequestAccessScope,
        user_id: &str,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    /// Support `serviceOwner(actor)` (holding-owner company authority).
    fn service_owner(
        &mut self,
        actor: &EmployeeRequestAccessActor,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;
    /// Support `teamHandlers(scope, teamId)` (empty without a team).
    fn team_handlers(
        &mut self,
        scope: &RequestAccessScope,
        team_id: Option<&str>,
    ) -> impl Future<Output = Result<Vec<RequestAccessHandlerFact>, Self::Error>> + Send;
    /// People Payroll `spendingStepCandidates(row, requester,
    /// preparers, step, decidedUserIds)`; `step` is the retained
    /// saved-route step JSON, `saved_pool` the retained saved pool.
    fn spending_step_candidates(
        &mut self,
        scope: &RequestAccessScope,
        requester: &str,
        preparers: &[String],
        step: &Value,
        saved_pool: &[String],
        decision_user_ids: &[String],
    ) -> impl Future<Output = Result<Vec<String>, Self::Error>> + Send;
    /// People Payroll `resourceRequestRoute(company, requester,
    /// preparer)`.
    fn resource_request_route(
        &mut self,
        company_id: &str,
        requester: &str,
        preparer: &str,
    ) -> impl Future<Output = Result<RequestAccessRouteFact, Self::Error>> + Send;
}

/// The retained two-site `REQUEST_NOT_FOUND` refusal, typed exactly:
/// the actor is outside the service workspace (or not a service
/// member), or the actor has no relationship to the request. Both
/// are deny-to-empty for the work binding (drop the candidate);
/// every other failure propagates as `Err`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RequestAccessOutcome {
    Granted(EmployeeRequestWorkAccess),
    OutsideWorkspace,
    NotAvailable,
}

fn source_invalid() -> BusinessError {
    BusinessError::invalid(
        "EMPLOYEE_REQUEST_ACCESS_SOURCE_INVALID",
        "The employee request approval route is malformed.",
    )
}

#[derive(Default)]
struct SavedStep {
    stage: Option<String>,
    user_id: Option<String>,
    required_role: Option<String>,
    snapshot: Option<Value>,
    raw: Value,
}

#[derive(Default)]
struct SavedApproval {
    step: Option<SavedStep>,
    current_index: usize,
    steps_have_spending_or_department: bool,
    route_blocked_reason: Option<String>,
    pool: Vec<String>,
    decision_user_ids: Vec<String>,
    decided_by: Option<String>,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_owned)
}

fn parse_saved(
    facts: &EmployeeRequestWorkFacts,
) -> Result<SavedApproval, BusinessError> {
    let root: Value = serde_json::from_str(&facts.approval_json).map_err(|_| source_invalid())?;
    let route = root.get("route").filter(|route| route.is_object());
    let steps: Vec<&Value> = route
        .and_then(|route| route.get("steps"))
        .and_then(Value::as_array)
        .map(|steps| steps.iter().collect())
        .unwrap_or_default();
    let current_step = root
        .get("currentStep")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let step_at = |index: i64| -> Option<SavedStep> {
        let raw = (*steps.get(usize::try_from(index).ok()?)?).clone();
        Some(SavedStep {
            stage: text(&raw, "stage"),
            user_id: text(&raw, "userId"),
            required_role: text(&raw, "requiredRole"),
            snapshot: raw.get("snapshot").filter(|snapshot| snapshot.is_object()).cloned(),
            raw,
        })
    };
    let pool = root
        .get("pool")
        .and_then(Value::as_array)
        .map(|pool| {
            pool.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let decision_user_ids = root
        .get("decisions")
        .and_then(Value::as_array)
        .map(|decisions| {
            decisions
                .iter()
                .filter_map(|decision| decision.get("userId"))
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok(SavedApproval {
        step: step_at(current_step),
        current_index: usize::try_from(current_step).unwrap_or(0),
        steps_have_spending_or_department: steps.iter().any(|step| {
            step.get("snapshot").is_some_and(|snapshot| {
                truthy_member(snapshot, "spendingPolicy")
                    || member_present(snapshot, "departmentPolicyVersion")
            })
        }),
        route_blocked_reason: route.and_then(|route| text(route, "blockedReason")),
        pool,
        decision_user_ids,
        decided_by: text(&root, "decidedBy"),
    })
}

/// Run the retained `requestAccess` decision for one request row
/// against the binding-bound sub-ports. `override` is the retained
/// superior-override flag (the work binding passes `false`).
pub async fn request_access<P: EmployeeRequestAccessPorts>(
    ports: &mut P,
    actor: &EmployeeRequestAccessActor,
    facts: &EmployeeRequestWorkFacts,
    override_: bool,
) -> Result<RequestAccessOutcome, P::Error> {
    let saved = parse_saved(facts).map_err(P::Error::from)?;
    let scope = RequestAccessScope {
        company_id: facts.company_id.clone(),
        branch_id: facts.branch_id.clone(),
        department_id: facts.department_id.clone(),
    };
    let current = saved.step.as_ref();
    let designated = current.is_some_and(|step| {
        step.snapshot
            .as_ref()
            .is_some_and(|snapshot| truthy_member(snapshot, "departmentPolicyVersion"))
    }) && actor.same_person(current.and_then(|step| step.user_id.as_deref()))
        && ports
            .department_step_eligible(
                &facts.company_id,
                &actor.user_id,
                current
                    .and_then(|step| step.snapshot.as_ref())
                    .unwrap_or(&Value::Null),
            )
            .await?;
    let superior = override_
        && facts.state == "awaiting_approval"
        && current.is_some_and(|step| step.stage.as_deref() == Some("department_approval"))
        && match current.and_then(|step| step.user_id.as_deref()) {
            Some(assigned) => {
                ports
                    .can_override_staff_step(
                        &StaffStepOverrideContext {
                            company_id: facts.company_id.clone(),
                            branch_id: facts.branch_id.clone(),
                            department_id: facts.department_id.clone(),
                            requester_user_id: facts.requester_user_id.clone(),
                            preparer_user_id: Some(facts.created_by.clone()),
                            assigned_user_id: assigned.to_owned(),
                        },
                        &StaffStepOverrideActor {
                            company_id: actor.company_id.clone(),
                            user_id: actor.user_id.clone(),
                            role: actor.role.clone(),
                            assignment_id: actor.assignment_id.clone(),
                        },
                    )
                    .await?
            }
            None => false,
        };
    if !designated
        && !superior
        && (!in_service_workspace(actor, &scope)
            || !ports.service_member(&scope, &actor.user_id).await?)
    {
        return Ok(RequestAccessOutcome::OutsideWorkspace);
    }
    let owner = ports.service_owner(actor).await?;
    let handlers = ports
        .team_handlers(&scope, facts.team_id.as_deref())
        .await?;
    let member = handlers
        .iter()
        .find(|handler| handler.user_id == actor.user_id)
        .cloned();
    let mut pool: Vec<String> = Vec::new();
    let mut route_blocked_reason: Option<String> = None;
    // (requiredRole, departmentPolicyVersion present) of the retained
    // route's current step, for the approver derivative below.
    let mut route_step: Option<(Option<String>, bool)> = None;
    if facts.state == "awaiting_approval" {
        if saved.steps_have_spending_or_department {
            route_blocked_reason = saved.route_blocked_reason.clone();
            if let Some(step) = current {
                route_step = Some((
                    step.required_role.clone(),
                    step.snapshot
                        .as_ref()
                        .is_some_and(|snapshot| member_present(snapshot, "departmentPolicyVersion")),
                ));
                pool = ports
                    .spending_step_candidates(
                        &scope,
                        &facts.requester_user_id,
                        std::slice::from_ref(&facts.created_by),
                        &step.raw,
                        &saved.pool,
                        &saved.decision_user_ids,
                    )
                    .await?;
            }
        } else {
            let route = ports
                .resource_request_route(
                    &facts.company_id,
                    &facts.requester_user_id,
                    &facts.created_by,
                )
                .await?;
            route_blocked_reason = route.blocked_reason.clone();
            if let Some(first) = route.steps.first() {
                pool = first
                    .candidate_user_ids
                    .iter()
                    .filter(|candidate| saved.pool.contains(candidate))
                    .cloned()
                    .collect();
            }
            let index = saved.current_index;
            route_step = route.steps.get(index).map(|step| {
                (
                    step.required_role.clone(),
                    step.department_policy_version_present,
                )
            });
        }
    }
    if superior {
        pool = vec![actor.user_id.clone()];
    }
    let own = request_own(actor, &facts.requester_user_id, &facts.created_by);
    let (required_role, department_policy_present) = route_step.unwrap_or_default();
    let approver = superior
        || (pool.iter().any(|candidate| actor.same_person(Some(candidate)))
            && (department_policy_present
                || has_workflow_permission(
                    actor,
                    required_role.as_deref().unwrap_or("people_manager"),
                )));
    if !own
        && !owner
        && member.is_none()
        && !approver
        && !saved
            .decision_user_ids
            .iter()
            .any(|decision| actor.same_person(Some(decision)))
        && !actor.same_person(saved.decided_by.as_deref())
    {
        return Ok(RequestAccessOutcome::NotAvailable);
    }
    Ok(RequestAccessOutcome::Granted(EmployeeRequestWorkAccess {
        own,
        assigned: member.is_some()
            && actor.same_person(facts.assignee_user_id.as_deref()),
        approval: approver,
        team: member.is_some(),
        owner,
        member_is_lead: member
            .as_ref()
            .is_some_and(|handler| handler.responsibility == "lead"),
        requester_is_actor: actor.user_id == facts.requester_user_id,
        approval_pool_empty: pool.is_empty(),
        route_blocked_reason,
        handlers_have_lead: handlers.iter().any(|handler| handler.responsibility == "lead"),
        handlers_contain_assignee: facts.assignee_user_id.as_ref().is_some_and(|assignee| {
            handlers.iter().any(|handler| &handler.user_id == assignee)
        }),
        approval_stage: current.and_then(|step| step.stage.clone()),
        // Retained detail reads the team name in its own team read,
        // outside `requestAccess`; the binding post-fills this field
        // from that read before mapping (see the public port docs).
        team_name: None,
    }))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::employee_request_work::EmployeeRequestWorkFacts;
    use crate::domain::request_access::RequestAccessRouteStepFact;
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;
    use erpx_platform_shared_server::public::{BusinessError, FailureKind};
    use serde_json::{Value, json};

    type Error = PgTransactionError<BusinessError>;

    #[derive(Default)]
    struct FakePorts {
        eligible: bool,
        can_override: bool,
        member: bool,
        owner: bool,
        handlers: Vec<RequestAccessHandlerFact>,
        spending_pool: Vec<String>,
        route: Option<RequestAccessRouteFact>,
        fail_owner: bool,
        member_calls: usize,
        eligible_calls: usize,
        override_calls: usize,
    }

    impl EmployeeRequestAccessPorts for FakePorts {
        type Error = Error;
        async fn department_step_eligible(
            &mut self,
            _company_id: &str,
            _user_id: &str,
            _snapshot: &Value,
        ) -> Result<bool, Error> {
            self.eligible_calls += 1;
            Ok(self.eligible)
        }
        async fn can_override_staff_step(
            &mut self,
            _context: &StaffStepOverrideContext,
            _actor: &StaffStepOverrideActor,
        ) -> Result<bool, Error> {
            self.override_calls += 1;
            Ok(self.can_override)
        }
        async fn service_member(
            &mut self,
            _scope: &RequestAccessScope,
            _user_id: &str,
        ) -> Result<bool, Error> {
            self.member_calls += 1;
            Ok(self.member)
        }
        async fn service_owner(
            &mut self,
            _actor: &EmployeeRequestAccessActor,
        ) -> Result<bool, Error> {
            if self.fail_owner {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "OWNER_DOWN",
                    "owner down",
                )
                .into());
            }
            Ok(self.owner)
        }
        async fn team_handlers(
            &mut self,
            _scope: &RequestAccessScope,
            _team_id: Option<&str>,
        ) -> Result<Vec<RequestAccessHandlerFact>, Error> {
            Ok(self.handlers.clone())
        }
        async fn spending_step_candidates(
            &mut self,
            _scope: &RequestAccessScope,
            _requester: &str,
            _preparers: &[String],
            _step: &Value,
            _saved_pool: &[String],
            _decision_user_ids: &[String],
        ) -> Result<Vec<String>, Error> {
            Ok(self.spending_pool.clone())
        }
        async fn resource_request_route(
            &mut self,
            _company_id: &str,
            _requester: &str,
            _preparer: &str,
        ) -> Result<RequestAccessRouteFact, Error> {
            Ok(self.route.clone().unwrap_or_default())
        }
    }

    fn actor(user: &str) -> EmployeeRequestAccessActor {
        EmployeeRequestAccessActor {
            user_id: user.into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            person_user_ids: vec![user.into()],
            role: "manager".into(),
            assignment_id: "grant".into(),
            permissions: vec!["workflow.people_manager".into()],
        }
    }

    fn facts(state: &str, approval: Value) -> EmployeeRequestWorkFacts {
        EmployeeRequestWorkFacts {
            id: "req-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            kind: "service".into(),
            category: "it".into(),
            state: state.into(),
            title: "Laptop help".into(),
            needed_date: None,
            blocked_reason: None,
            updated_at: 42,
            requester_user_id: "requester-1".into(),
            created_by: "creator-1".into(),
            team_id: Some("team-1".into()),
            assignee_user_id: Some("handler-1".into()),
            approval_json: approval.to_string(),
        }
    }

    fn handler(user: &str, responsibility: &str) -> RequestAccessHandlerFact {
        RequestAccessHandlerFact {
            user_id: user.into(),
            responsibility: responsibility.into(),
            name: user.into(),
        }
    }

    #[tokio::test]
    async fn own_requester_member_grants() {
        // Retained gate 1 still applies to the requester: workspace +
        // service membership are required unless designated/superior.
        let mut ports = FakePorts {
            member: true,
            ..Default::default()
        };
        let outcome = request_access(
            &mut ports,
            &actor("requester-1"),
            &facts("draft", json!({"decision": "pending"})),
            false,
        )
        .await
        .unwrap();
        match outcome {
            RequestAccessOutcome::Granted(access) => {
                assert!(access.own);
                assert!(access.requester_is_actor);
                assert!(!access.team);
            }
            other => panic!("expected granted own, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn out_of_workspace_denies_without_membership_probe() {
        let mut ports = FakePorts::default();
        let mut foreign = actor("outsider");
        foreign.branch_id = Some("branch-2".into());
        let outcome = request_access(
            &mut ports,
            &foreign,
            &facts("draft", json!({"decision": "pending"})),
            false,
        )
        .await
        .unwrap();
        assert_eq!(outcome, RequestAccessOutcome::OutsideWorkspace);
        assert_eq!(ports.member_calls, 0, "membership probe short-circuited");
    }

    #[tokio::test]
    async fn in_workspace_member_without_relationship_is_not_available() {
        // Gate 1 passes (in workspace + service member); gate 2 denies:
        // no own/owner/handler/approver/decision relationship.
        let mut ports = FakePorts {
            member: true,
            ..Default::default()
        };
        let outcome = request_access(
            &mut ports,
            &actor("colleague"),
            &facts("draft", json!({"decision": "pending"})),
            false,
        )
        .await
        .unwrap();
        assert_eq!(outcome, RequestAccessOutcome::NotAvailable);
        assert_eq!(ports.member_calls, 1);
    }

    #[tokio::test]
    async fn designated_department_step_bypasses_workspace_gate() {
        let approval = json!({
            "route": {"steps": [{"stage": "department_approval", "userId": "designated-1",
                "snapshot": {"departmentPolicyVersion": 3}}]},
            "pool": []
        });
        let mut ports = FakePorts {
            eligible: true,
            spending_pool: vec!["designated-1".into()],
            ..Default::default()
        };
        let mut outsider = actor("designated-1");
        outsider.branch_id = Some("branch-2".into());
        let outcome = request_access(
            &mut ports,
            &outsider,
            &facts("awaiting_approval", approval),
            false,
        )
        .await
        .unwrap();
        match outcome {
            RequestAccessOutcome::Granted(access) => {
                assert!(access.approval);
                assert!(!access.approval_pool_empty);
            }
            other => panic!("expected designated grant, got {other:?}"),
        }
        assert_eq!(ports.eligible_calls, 1);
    }

    #[tokio::test]
    async fn superior_override_grants_and_fills_pool() {
        let approval = json!({
            "route": {"steps": [{"stage": "department_approval", "userId": "designated-1",
                "snapshot": {"departmentPolicyVersion": 3}}]},
            "pool": []
        });
        let mut ports = FakePorts {
            can_override: true,
            ..Default::default()
        };
        let mut superior = actor("manager-1");
        superior.branch_id = Some("branch-2".into());
        let outcome = request_access(
            &mut ports,
            &superior,
            &facts("awaiting_approval", approval),
            true,
        )
        .await
        .unwrap();
        match outcome {
            RequestAccessOutcome::Granted(access) => {
                assert!(access.approval);
                assert!(!access.approval_pool_empty);
                assert_eq!(access.approval_stage.as_deref(), Some("department_approval"));
            }
            other => panic!("expected superior grant, got {other:?}"),
        }
        assert_eq!(ports.override_calls, 1);
    }

    #[tokio::test]
    async fn team_lead_handler_facts_fill() {
        let mut ports = FakePorts {
            member: true,
            handlers: vec![handler("handler-1", "lead"), handler("other-1", "member")],
            ..Default::default()
        };
        let outcome = request_access(
            &mut ports,
            &actor("handler-1"),
            &facts("queued", json!({"decision": "approved"})),
            false,
        )
        .await
        .unwrap();
        match outcome {
            RequestAccessOutcome::Granted(access) => {
                assert!(access.team);
                assert!(access.assigned);
                assert!(access.member_is_lead);
                assert!(access.handlers_have_lead);
                assert!(access.handlers_contain_assignee);
            }
            other => panic!("expected handler grant, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn resource_route_pool_and_blocked_reason_fill() {
        let approval = json!({
            "route": {"steps": [{"stage": "supervisor", "userId": "approver-1"}]},
            "pool": ["approver-alias"],
            "decisions": []
        });
        let mut ports = FakePorts {
            member: true,
            route: Some(RequestAccessRouteFact {
                steps: vec![RequestAccessRouteStepFact {
                    candidate_user_ids: vec!["approver-alias".into(), "other-1".into()],
                    required_role: None,
                    department_policy_version_present: false,
                }],
                blocked_reason: Some("Route suspended".into()),
            }),
            ..Default::default()
        };
        let mut approver = actor("approver-1");
        approver.person_user_ids = vec!["approver-alias".into()];
        let outcome = request_access(
            &mut ports,
            &approver,
            &facts("awaiting_approval", approval),
            false,
        )
        .await
        .unwrap();
        match outcome {
            RequestAccessOutcome::Granted(access) => {
                assert!(access.approval, "alias pool member with workflow permission approves");
                assert!(!access.approval_pool_empty);
                assert_eq!(access.route_blocked_reason.as_deref(), Some("Route suspended"));
            }
            other => panic!("expected approver grant, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn request_access_over_postgres_facts() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        use super::fixture;
        use crate::adapters::employee_request_work::read_employee_request_work_facts;
        use crate::domain::employee_request_source::EmployeeRequestScope;
        use erpx_platform_runtime_server::public::postgres::{
            DatabasePool, MigrationTrack, load_migrations, migrate_database,
        };
        use sqlx::Connection;

        async fn setup(pool: &DatabasePool) {
            let root =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
            let files = load_migrations(root, MigrationTrack::HoldingWrite)
                .await
                .unwrap();
            migrate_database(pool, MigrationTrack::HoldingWrite, &files)
                .await
                .unwrap();
            sqlx::raw_sql(
                "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
                 ('company','company','main-company','Company','company',NULL),\
                 ('branch-1','branch','one','Branch One','company','branch-1'),\
                 ('dept-1','department','dept-one','Dept One','company','branch-1');\
                 INSERT INTO employee_requests(id,company_id,branch_id,department_id,kind,category,title,state,version,evidence_version,items_json,approval_json,needed_date,blocked_reason,requester_user_id,created_by,team_id,assignee_user_id,created_at,updated_at) VALUES \
                 ('req-own','company','branch-1','dept-1','service','it','Laptop help','draft',1,1,'[]','{\"decision\":\"pending\"}',NULL,NULL,'requester-1','creator-1',NULL,NULL,10,111)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
        }

        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let scope = EmployeeRequestScope {
                company_id: "company".into(),
                branch_id: Some("branch-1".into()),
                department_id: Some("dept-1".into()),
            };
            let facts = read_employee_request_work_facts(&mut transaction, &scope, "req-own")
                .await
                .unwrap();
            let mut ports = FakePorts {
                member: true,
                ..Default::default()
            };
            let outcome = request_access(&mut ports, &actor("requester-1"), &facts, false)
                .await
                .unwrap();
            match outcome {
                RequestAccessOutcome::Granted(access) => {
                    assert!(access.own);
                    assert!(access.requester_is_actor);
                }
                other => panic!("expected own grant over postgres facts, got {other:?}"),
            }
            let outcome = request_access(&mut ports, &actor("colleague-1"), &facts, false)
                .await
                .unwrap();
            assert_eq!(outcome, RequestAccessOutcome::NotAvailable);
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn subport_failure_propagates_never_denies() {
        let mut ports = FakePorts {
            member: true,
            fail_owner: true,
            ..Default::default()
        };
        let error = request_access(
            &mut ports,
            &actor("requester-1"),
            &facts("draft", json!({"decision": "pending"})),
            false,
        )
        .await
        .unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.kind, FailureKind::Unavailable);
                assert_eq!(error.code, "OWNER_DOWN");
            }
            PgTransactionError::Persistence(_) => panic!("business failure must stay business"),
        }
    }
}
