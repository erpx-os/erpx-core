//! Workflow-inherent task route computation: exact Rust port of
//! retained TS `taskRoute` (`application/approvals.ts:195-222`).
//!
//! Semantics mirror TS field-for-field:
//! - the assignee's exactly-one active-staff read runs first;
//! - approver lists over 20 entries or with duplicates refuse
//!   `APPROVAL_STEPS_INVALID`;
//! - a user equal to the assignee, or (start phase) the creator,
//!   refuses `SELF_APPROVAL`, and every listed user must resolve
//!   to exactly one active engagement;
//! - a self-submitted task in a department scope (non-service)
//!   prepends the department route (bound through
//!   [`TaskDepartmentRoutePort`] — the Organization owner's
//!   `staff_department_route` computation); its blocked reason
//!   surfaces verbatim (`DEPARTMENT_FLOW_REQUIRED` in TS);
//! - any business refusal above returns the blocked route
//!   `{steps: [], checks: [], blocked_reason: error.message}`
//!   instead of throwing, exactly like the TS catch arm.
//!   Persistence failures propagate unchanged.
//!
//! The department arm stays a port because its route computation
//! (department head, reporting chain, version checks) is
//! Organization-owned; composition binds it 1:1 from the landed
//! `staff_department_route` fact. The default port fails loud.
use crate::adapters::approval_open_guards::RouteGuardCheck;
use crate::adapters::flow_resolution_sql::SQL_STAFF_ACTIVE_PERSON;
use crate::adapters::staff_approval::StaffApprovalStep;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Record scope the route is computed for (retained `RecordScope`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRouteScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// The department arm's route fact, mirrored 1:1 from the
/// Organization owner's `DepartmentRouteFact` (composition maps).
#[derive(Clone, Debug, Default)]
pub struct TaskDepartmentRouteFact {
    pub steps: Vec<StaffApprovalStep>,
    pub checks: Vec<RouteGuardCheck>,
    pub blocked_reason: Option<String>,
}

/// Department-route port bound by composition to the Organization
/// owner's staff department route computation.
pub trait TaskDepartmentRoutePort: Send + Sync {
    fn department_route<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _user_id: &'a str,
        _now: i64,
    ) -> PgWorkFuture<'a, TaskDepartmentRouteFact, BusinessError> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "TASK_ROUTE_DEPARTMENT_PORT_UNAVAILABLE",
                "The department route port is not bound.",
            )
            .into())
        })
    }
}

impl TaskDepartmentRoutePort for () {}

/// The computed task route (retained `ApprovalRoute` subset).
#[derive(Clone, Debug)]
pub struct TaskRoute {
    pub scope: TaskRouteScope,
    pub steps: Vec<StaffApprovalStep>,
    pub checks: Vec<RouteGuardCheck>,
    pub blocked_reason: Option<String>,
}

fn staff_link_required(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "STAFF_LINK_REQUIRED", message)
}

const NO_ENGAGEMENT: &str =
    "An active employee or contractor engagement and account are required in this company.";

async fn scope_hint_valid(connection: &mut PgConnection, scope: &TaskRouteScope) -> TxResult<bool> {
    for (hint, kind) in [(&scope.branch_id, "branch"), (&scope.department_id, "department")] {
        if let Some(id) = hint {
            let valid: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind=$3 AND status='active')",
            )
            .bind(id.as_str())
            .bind(scope.company_id.as_str())
            .bind(kind)
            .fetch_one(&mut *connection)
            .await?;
            if !valid {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// Exactly-one active-staff read (retained `activeStaff`): zero or
/// multiple active engagements are the two retained refusals.
async fn active_staff(
    connection: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    now: i64,
) -> TxResult<()> {
    let rows = sqlx::query(SQL_STAFF_ACTIVE_PERSON)
        .bind(company_id)
        .bind(now)
        .bind(now)
        .bind(user_id)
        .fetch_all(&mut *connection)
        .await?;
    if rows.len() > 1 {
        return Err(staff_link_required(
            "Multiple active engagements need correction before this action.",
        )
        .into());
    }
    if rows.is_empty() {
        return Err(staff_link_required(NO_ENGAGEMENT).into());
    }
    Ok(())
}

fn blocked(scope: TaskRouteScope, reason: String) -> TaskRoute {
    TaskRoute {
        scope,
        steps: Vec::new(),
        checks: Vec::new(),
        blocked_reason: Some(reason),
    }
}

/// Retained `taskRoute(scope, creator, assignee, phase, users,
/// serviceTask)` inputs over the caller's connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskRouteInput<'a> {
    pub creator: &'a str,
    pub assignee: &'a str,
    pub phase: &'a str,
    pub users: &'a [String],
    pub service_task: bool,
    pub now: i64,
}

pub async fn task_route<P: TaskDepartmentRoutePort>(
    connection: &mut PgConnection,
    port: &P,
    scope: TaskRouteScope,
    input: TaskRouteInput<'_>,
) -> TxResult<TaskRoute> {
    match task_route_inner(connection, port, &scope, input).await {
        Ok(route) => Ok(route),
        Err(PgTransactionError::Business(error))
            if matches!(error.kind, FailureKind::InvalidInput | FailureKind::Conflict) =>
        {
            Ok(blocked(scope, error.message.to_owned()))
        }
        Err(other) => Err(other),
    }
}

async fn task_route_inner<P: TaskDepartmentRoutePort>(
    connection: &mut PgConnection,
    port: &P,
    scope: &TaskRouteScope,
    input: TaskRouteInput<'_>,
) -> TxResult<TaskRoute> {
    let TaskRouteInput {
        creator,
        assignee,
        phase,
        users,
        service_task,
        now,
    } = input;
    if !scope_hint_valid(connection, scope).await? {
        return Err(staff_link_required(NO_ENGAGEMENT).into());
    }
    active_staff(connection, &scope.company_id, assignee, now).await?;
    let duplicate = users.iter().collect::<std::collections::HashSet<_>>().len() != users.len();
    if users.len() > 20 || duplicate {
        return Err(BusinessError::invalid(
            "APPROVAL_STEPS_INVALID",
            "Choose up to twenty different ordered approvers per phase.",
        )
        .into());
    }
    for user in users {
        if user == assignee || (phase == "start" && user == creator) {
            return Err(BusinessError::invalid(
                "SELF_APPROVAL",
                "Assignees cannot approve their work; creators cannot approve their own start request.",
            )
            .into());
        }
        active_staff(connection, &scope.company_id, user, now).await?;
    }
    let mut steps = Vec::new();
    let mut checks = Vec::new();
    if !users.is_empty() && creator == assignee && scope.department_id.is_some() && !service_task {
        let department = port
            .department_route(connection, &scope.company_id, assignee, now)
            .await?;
        if let Some(reason) = department.blocked_reason {
            // TS throws DEPARTMENT_FLOW_REQUIRED(reason) and the
            // catch arm surfaces the same text as blockedReason.
            return Ok(blocked(scope.clone(), reason));
        }
        for step in &department.steps {
            let self_approval = step.user_id == assignee
                || step.candidate_user_ids.iter().any(|candidate| candidate == assignee)
                || (phase == "start"
                    && (step.user_id == creator
                        || step.candidate_user_ids.iter().any(|candidate| candidate == creator)));
            if self_approval {
                return Err(BusinessError::invalid(
                    "SELF_APPROVAL",
                    "Assignees cannot approve their work; creators cannot approve their own start request.",
                )
                .into());
            }
            active_staff(connection, &scope.company_id, &step.user_id, now).await?;
            for candidate in &step.candidate_user_ids {
                active_staff(connection, &scope.company_id, candidate, now).await?;
            }
        }
        steps.extend(department.steps);
        checks = department.checks;
    }
    steps.extend(users.iter().map(|user| StaffApprovalStep {
        user_id: user.clone(),
        authority: "named".into(),
        candidate_user_ids: Vec::new(),
        required_role: None,
        stage: None,
        snapshot_json: None,
    }));
    Ok(TaskRoute {
        scope: scope.clone(),
        steps,
        checks,
        blocked_reason: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PgUnitOfWork, TransactionOptions, load_migrations,
        migrate_database,
    };

    use std::sync::{Arc, Mutex};

    const NOW: i64 = 1_700_000_000_000;

    #[derive(Default)]
    struct StubDepartment {
        fact: TaskDepartmentRouteFact,
        calls: Arc<Mutex<usize>>,
    }

    impl StubDepartment {
        fn returning(fact: TaskDepartmentRouteFact) -> Self {
            Self {
                fact,
                calls: Arc::new(Mutex::new(0)),
            }
        }
    }

    impl TaskDepartmentRoutePort for StubDepartment {
        fn department_route<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _company_id: &'a str,
            _user_id: &'a str,
            _now: i64,
        ) -> PgWorkFuture<'a, TaskDepartmentRouteFact, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            let fact = self.fact.clone();
            Box::pin(async move { Ok(fact) })
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('other-company','company','other-company','Other Company','other-company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('dept-1','department','ops','Operations','company','branch-1'),\
             ('branch-foreign','branch','foreign-branch','Foreign branch','other-company','branch-foreign'),\
             ('dept-foreign','department','foreign-dept','Foreign department','other-company','branch-foreign');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','owner','Owner',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','owner',1,'[\"organization.manage\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-creator','creator','company','Creator User','TH','active',1,'system',0,0),\
             ('p-assignee','assignee','company','Assignee User','TH','active',1,'system',0,0),\
             ('p-alice','alice','company','Alice User','TH','active',1,'system',0,0),\
             ('p-mgr','mgr','company','Manager User','TH','active',1,'system',0,0),\
             ('p-multi','multi','company','Multi User','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-creator','p-creator','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-assignee','p-assignee','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-alice','p-alice','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-mgr','p-mgr','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-multi-1','p-multi','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-multi-2','p-multi','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-creator','creator','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-assignee','assignee','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-alice','alice','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-mgr','mgr','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-multi','multi','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-ghost','ghost','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn scope(department: Option<&str>) -> TaskRouteScope {
        TaskRouteScope {
            company_id: "company".into(),
            branch_id: None,
            department_id: department.map(str::to_owned),
        }
    }

    struct RouteRunArgs<'a> {
        scope: TaskRouteScope,
        creator: &'a str,
        assignee: &'a str,
        phase: &'a str,
        users: &'a [String],
        service: bool,
    }

    async fn run<P: TaskDepartmentRoutePort + Sync + 'static>(
        pool: &DatabasePool,
        port: Arc<P>,
        args: RouteRunArgs<'_>,
    ) -> TaskRoute {
        run_result(pool, port, args).await.unwrap()
    }

    async fn run_result<P: TaskDepartmentRoutePort + Sync + 'static>(
        pool: &DatabasePool,
        port: Arc<P>,
        args: RouteRunArgs<'_>,
    ) -> TxResult<TaskRoute> {
        let RouteRunArgs {
            scope,
            creator,
            assignee,
            phase,
            users,
            service,
        } = args;
        let users: Vec<String> = users.iter().map(|u| (*u).to_owned()).collect();
        let creator = creator.to_owned();
        let assignee = assignee.to_owned();
        let phase = phase.to_owned();
        PgUnitOfWork::new(pool.clone())
            .run(TransactionOptions::default(), move |c| {
                let port = port.clone();
                let scope = scope.clone();
                let users = users.clone();
                let creator = creator.clone();
                let assignee = assignee.clone();
                let phase = phase.clone();
                Box::pin(async move {
                    task_route(
                        c,
                        &*port,
                        scope,
                        TaskRouteInput {
                            creator: &creator,
                            assignee: &assignee,
                            phase: &phase,
                            users: &users,
                            service_task: service,
                            now: NOW,
                        },
                    )
                    .await
                })
            })
            .await
    }

    fn dept_step() -> StaffApprovalStep {
        StaffApprovalStep {
            user_id: "mgr".into(),
            authority: "department".into(),
            candidate_user_ids: vec!["mgr".into()],
            required_role: None,
            stage: Some("department_approval".into()),
            snapshot_json: Some("{\"departmentPolicyVersion\":1}".into()),
        }
    }

    #[tokio::test]
    async fn happy_department_and_plain_paths() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let port = Arc::new(StubDepartment::returning(TaskDepartmentRouteFact {
                steps: vec![dept_step()],
                checks: vec![RouteGuardCheck {
                    query: "EXISTS(SELECT 1 FROM hr_people WHERE user_id=?)".into(),
                    args: vec![serde_json::Value::String("mgr".into())],
                }],
                blocked_reason: None,
            }));
            // Self-submitted in a department: department steps first.
            let route = run(
                &pool,
                port.clone(),
                RouteRunArgs {
                    scope: scope(Some("dept-1")),
                    creator: "assignee",
                    assignee: "assignee",
                    phase: "start",
                    users: &["alice".into()],
                    service: false,
                },
            )
            .await;
            assert_eq!(route.blocked_reason, None);
            assert_eq!(route.steps.len(), 2);
            assert_eq!(route.steps[0].authority, "department");
            assert_eq!(route.steps[1].user_id, "alice");
            assert_eq!(route.steps[1].authority, "named");
            assert_eq!(route.checks.len(), 1);
            assert_eq!(*port.calls.lock().unwrap(), 1);

            // Other-assigned task: no department arm, no port call.
            let plain = run(
                &pool,
                port.clone(),
                RouteRunArgs {
                    scope: scope(Some("dept-1")),
                    creator: "creator",
                    assignee: "assignee",
                    phase: "start",
                    users: &["alice".into()],
                    service: false,
                },
            )
            .await;
            assert_eq!(plain.steps.len(), 1);
            assert_eq!(plain.blocked_reason, None);
            assert_eq!(*port.calls.lock().unwrap(), 1);

            // Service task skips the department arm even self-submitted.
            let service = run(
                &pool,
                port.clone(),
                RouteRunArgs {
                    scope: scope(Some("dept-1")),
                    creator: "assignee",
                    assignee: "assignee",
                    phase: "start",
                    users: &["alice".into()],
                    service: true,
                },
            )
            .await;
            assert_eq!(service.steps.len(), 1);
            assert_eq!(*port.calls.lock().unwrap(), 1);
        })
        .await;
    }

    #[tokio::test]
    async fn blocked_reasons_match_retained_messages() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let port = Arc::new(StubDepartment::default());

            // No active engagement for the assignee.
            let route = run(&pool, port.clone(), RouteRunArgs { scope: scope(None), creator: "creator", assignee: "ghost", phase: "start", users: &[], service: false }).await;
            assert_eq!(
                route.blocked_reason.as_deref(),
                Some("An active employee or contractor engagement and account are required in this company.")
            );
            assert!(route.steps.is_empty());

            // Multiple active engagements.
            let route = run(&pool, port.clone(), RouteRunArgs { scope: scope(None), creator: "creator", assignee: "multi", phase: "start", users: &[], service: false }).await;
            assert_eq!(
                route.blocked_reason.as_deref(),
                Some("Multiple active engagements need correction before this action.")
            );

            // Self-approval arms.
            let route = run(&pool, port.clone(), RouteRunArgs { scope: scope(None), creator: "creator", assignee: "assignee", phase: "start", users: &["assignee".into()], service: false })
            .await;
            assert_eq!(
                route.blocked_reason.as_deref(),
                Some("Assignees cannot approve their work; creators cannot approve their own start request.")
            );
            let route = run(&pool, port.clone(), RouteRunArgs { scope: scope(None), creator: "creator", assignee: "assignee", phase: "start", users: &["creator".into()], service: false })
            .await;
            assert!(route.blocked_reason.is_some());

            // Too many / duplicate approvers.
            let many: Vec<String> = (0..21).map(|i| format!("user-{i}")).collect();
            let route = run(&pool, port.clone(), RouteRunArgs { scope: scope(None), creator: "creator", assignee: "assignee", phase: "start", users: &many, service: false }).await;
            assert_eq!(
                route.blocked_reason.as_deref(),
                Some("Choose up to twenty different ordered approvers per phase.")
            );
            let route = run(&pool, port.clone(), RouteRunArgs { scope: scope(None), creator: "creator", assignee: "assignee", phase: "completion", users: &["alice".into(), "alice".into()], service: false })
            .await;
            assert!(route.blocked_reason.is_some());

            // Department arm blocked reason passes through verbatim.
            let blocked_port = Arc::new(StubDepartment::returning(TaskDepartmentRouteFact {
                steps: vec![],
                checks: vec![],
                blocked_reason: Some("Set the requester's department before submission.".into()),
            }));
            let route = run(&pool, blocked_port, RouteRunArgs { scope: scope(Some("dept-1")), creator: "assignee", assignee: "assignee", phase: "start", users: &["alice".into()], service: false })
            .await;
            assert_eq!(
                route.blocked_reason.as_deref(),
                Some("Set the requester's department before submission.")
            );
            assert!(route.steps.is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn foreign_scope_hints_and_department_steps_are_rejected() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let port = Arc::new(StubDepartment::returning(TaskDepartmentRouteFact {
                steps: vec![dept_step()],
                checks: vec![],
                blocked_reason: None,
            }));
            let foreign_department = TaskRouteScope {
                company_id: "company".into(),
                branch_id: None,
                department_id: Some("dept-foreign".into()),
            };
            let known = run(
                &pool,
                port.clone(),
                RouteRunArgs {
                    scope: foreign_department.clone(),
                    creator: "assignee",
                    assignee: "assignee",
                    phase: "start",
                    users: &["alice".into()],
                    service: false,
                },
            )
            .await;
            assert_eq!(known.blocked_reason.as_deref(), Some(NO_ENGAGEMENT));
            assert!(known.steps.is_empty());
            let unknown = run(
                &pool,
                port.clone(),
                RouteRunArgs {
                    scope: foreign_department,
                    creator: "creator",
                    assignee: "ghost",
                    phase: "start",
                    users: &[],
                    service: false,
                },
            )
            .await;
            assert_eq!(unknown.blocked_reason, known.blocked_reason);
            assert_eq!(*port.calls.lock().unwrap(), 0);
            let foreign_branch = run(
                &pool,
                port.clone(),
                RouteRunArgs {
                    scope: TaskRouteScope {
                        company_id: "company".into(),
                        branch_id: Some("branch-foreign".into()),
                        department_id: None,
                    },
                    creator: "creator",
                    assignee: "assignee",
                    phase: "start",
                    users: &["alice".into()],
                    service: false,
                },
            )
            .await;
            assert_eq!(foreign_branch.blocked_reason, known.blocked_reason);
            assert_eq!(*port.calls.lock().unwrap(), 0);
            let foreign_step = Arc::new(StubDepartment::returning(TaskDepartmentRouteFact {
                steps: vec![StaffApprovalStep {
                    user_id: "ghost".into(),
                    authority: "department".into(),
                    candidate_user_ids: vec!["ghost".into()],
                    required_role: None,
                    stage: Some("department_approval".into()),
                    snapshot_json: None,
                }],
                checks: vec![],
                blocked_reason: None,
            }));
            let route = run(
                &pool,
                foreign_step,
                RouteRunArgs {
                    scope: scope(Some("dept-1")),
                    creator: "assignee",
                    assignee: "assignee",
                    phase: "start",
                    users: &["alice".into()],
                    service: false,
                },
            )
            .await;
            assert_eq!(route.blocked_reason.as_deref(), Some(NO_ENGAGEMENT));
            assert!(route.steps.is_empty());
        })
        .await;
    }

    #[tokio::test]
    async fn unbound_port_error_propagates() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let result = run_result(
                &pool,
                Arc::new(()),
                RouteRunArgs {
                    scope: scope(Some("dept-1")),
                    creator: "assignee",
                    assignee: "assignee",
                    phase: "start",
                    users: &["alice".into()],
                    service: false,
                },
            )
            .await;
            match result {
                Err(PgTransactionError::Business(error)) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "TASK_ROUTE_DEPARTMENT_PORT_UNAVAILABLE");
                }
                other => panic!("expected unavailable department port error, got {other:?}"),
            }
        })
        .await;
    }
}
