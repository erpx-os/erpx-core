#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_identity_access_server::public::control_read_plan::plan as identity_plan;
use erpx_people_payroll_server::public::people_lifecycle_drain::{
    LifecycleClaimMode, LifecycleDrainPorts, LifecycleFinanceFlushPort, LifecycleFuture,
    LifecycleIdentityPort, LifecycleOrgDraftsPort, LifecycleOrganizationPort, LifecyclePay,
    LifecyclePolicy, LifecyclePosition, LifecyclePurchasePort, LifecycleProjectWorkerPort,
    ProjectJobStarted, ProjectWorkerTarget, PurchaseStarted, drain_people_lifecycle,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, load_migrations, migrate_database, MigrationTrack,
};
use erpx_platform_shared_server::public::BusinessError;
use erpx_workflow_server::public::workflow_wave3::{
    WF_NATIVE_LIFECYCLE_WORKER_OUTBOX, plan as workflow_plan,
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection, Row};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

type LifecycleError = PgTransactionError<BusinessError>;

const NOW: i64 = 1_700_000_000_000;

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut index = 0usize;
    for c in sql.chars() {
        if c == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(c);
        }
    }
    out
}

fn bind_values<'q>(
    mut query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
    values: &[Value],
) -> sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments> {
    for value in values {
        query = match value {
            Value::String(text) => match serde_json::from_str::<Value>(text) {
                Ok(parsed @ (Value::Object(_) | Value::Array(_))) => query.bind(parsed),
                _ => query.bind(text.clone()),
            },
            Value::Number(number) => query.bind(number.as_i64().unwrap_or(0)),
            Value::Null => query.bind(Option::<String>::None),
            Value::Object(_) | Value::Array(_) => query.bind(value.clone()),
            _ => query.bind(value.to_string()),
        };
    }
    query
}

fn biz(error: BusinessError) -> LifecycleError {
    PgTransactionError::Business(error)
}

async fn run_identity(
    connection: &mut PgConnection,
    kind: &str,
    values: Vec<Value>,
) -> Result<Vec<sqlx::postgres::PgRow>, LifecycleError> {
    let plan = identity_plan(kind, &values).map_err(biz)?;
    let rows = bind_values(sqlx::query(plan.sql), &plan.values)
        .fetch_all(&mut *connection)
        .await?;
    Ok(rows)
}

async fn run_org(
    connection: &mut PgConnection,
    kind: &str,
    values: Vec<Value>,
) -> Result<Vec<sqlx::postgres::PgRow>, LifecycleError> {
    let sql = erpx_organization_server::public::sql_for(kind, &values)
        .ok_or_else(|| biz(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Unavailable,
            "LIFECYCLE_RETRY_REQUIRED",
            "The organization statement is unavailable.",
        )))?;
    let rows = bind_values(sqlx::query(AssertSqlSafe(numbered(&sql))), &values)
        .fetch_all(&mut *connection)
        .await?;
    Ok(rows)
}

fn text_of(row: &sqlx::postgres::PgRow, column: &str) -> String {
    row.try_get::<String, _>(column).unwrap_or_default()
}

fn opt_text_of(row: &sqlx::postgres::PgRow, column: &str) -> Option<String> {
    row.try_get::<Option<String>, _>(column).ok().flatten()
}

struct TestIdentity;

impl LifecycleIdentityPort<LifecycleError> for TestIdentity {
    fn revoke_assignments<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            run_identity(
                connection,
                "pc_lifecycle_worker_revoke_assignments",
                vec![json!(company_id), json!(person_id), json!(effective_at)],
            )
            .await?;
            Ok(())
        })
    }

    fn clear_active_contexts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_id: &'a str,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            run_identity(
                connection,
                "pc_lifecycle_worker_clear_active_contexts",
                vec![json!(company_id), json!(person_id)],
            )
            .await?;
            Ok(())
        })
    }

    fn authority_valid<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        authorizing_assignment_id: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, bool, LifecycleError> {
        Box::pin(async move {
            let rows = run_identity(
                connection,
                "pc_lifecycle_worker_authority",
                vec![json!(authorizing_assignment_id), json!(now)],
            )
            .await?;
            Ok(!rows.is_empty())
        })
    }

    fn revoke_case_assignments<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            run_identity(
                connection,
                "pc_lifecycle_worker_revoke_case_assignments",
                vec![
                    json!(company_id),
                    json!(person_id),
                    json!(effective_at),
                    json!(case_id),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn revoke_cutoff<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        person_id: &'a str,
        effective_at: i64,
        case_id: &'a str,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            run_identity(
                connection,
                "pc_lifecycle_worker_revoke_cutoff",
                vec![
                    json!(company_id),
                    json!(person_id),
                    json!(effective_at),
                    json!(case_id),
                ],
            )
            .await?;
            Ok(())
        })
    }

    fn applied_audit_insert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        value: &'a str,
        company_id: &'a str,
        case_id: &'a str,
        payload: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            run_identity(
                connection,
                "pc_lifecycle_applied_audit_insert",
                vec![
                    json!(value),
                    json!(company_id),
                    json!(case_id),
                    json!(payload),
                    json!(now),
                ],
            )
            .await?;
            Ok(())
        })
    }
}

struct TestOrganization;

impl LifecycleOrganizationPort<LifecycleError> for TestOrganization {
    fn read_position<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        position_id: Option<&'a str>,
    ) -> LifecycleFuture<'a, Option<LifecyclePosition>, LifecycleError> {
        Box::pin(async move {
            let rows = run_org(
                connection,
                "lifecycle_read_rehire_position",
                vec![json!(company_id), json!(position_id)],
            )
            .await?;
            Ok(rows.first().map(|row| {
                let is_ceo = row
                    .try_get::<i64, _>("is_ceo")
                    .map(|v| v != 0)
                    .unwrap_or_else(|_| {
                        row.try_get::<i32, _>("is_ceo")
                            .map(|v| v != 0)
                            .unwrap_or(false)
                    });
                LifecyclePosition {
                    id: text_of(row, "id"),
                    is_ceo,
                    level_id: text_of(row, "level_id"),
                    branch_id: opt_text_of(row, "branch_id"),
                    department_id: opt_text_of(row, "department_id"),
                    title: text_of(row, "title"),
                }
            }))
        })
    }

    fn manager_eligible<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        manager: &'a str,
        company_id: &'a str,
        level_id: &'a str,
    ) -> LifecycleFuture<'a, bool, LifecycleError> {
        Box::pin(async move {
            let rows = run_org(
                connection,
                "lifecycle_read_rehire_engagement",
                vec![json!(level_id), json!(manager), json!(company_id)],
            )
            .await?;
            Ok(!rows.is_empty())
        })
    }

    fn read_pay<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        position_id: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecyclePay>, LifecycleError> {
        Box::pin(async move {
            let rows = run_org(
                connection,
                "lifecycle_read_position_pay",
                vec![json!(company_id), json!(position_id)],
            )
            .await?;
            Ok(rows.first().map(|row| LifecyclePay {
                pay_group_id: text_of(row, "pay_group_id"),
                currency: text_of(row, "currency"),
                monthly_amount_minor: row
                    .try_get::<i64, _>("monthly_amount_minor")
                    .unwrap_or(0),
            }))
        })
    }

    fn read_policy<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        level_id: &'a str,
    ) -> LifecycleFuture<'a, Option<LifecyclePolicy>, LifecycleError> {
        Box::pin(async move {
            let rows = run_org(
                connection,
                "lifecycle_read_leave_default",
                vec![json!(company_id), json!(level_id)],
            )
            .await?;
            Ok(rows.first().map(|row| LifecyclePolicy {
                policy_version_id: text_of(row, "policy_version_id"),
                effective_from: text_of(row, "effective_from"),
            }))
        })
    }
}

struct TestWorkflow;

impl erpx_people_payroll_server::public::people_lifecycle_drain::LifecycleWorkflowPort<
    LifecycleError,
> for TestWorkflow
{
    fn applied_outbox<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        value: &'a str,
        actor: &'a str,
        case_id: &'a str,
        version: i64,
        payload: &'a str,
        now: i64,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move {
            let plan = workflow_plan(
                WF_NATIVE_LIFECYCLE_WORKER_OUTBOX,
                vec![
                    json!(value),
                    json!(actor),
                    json!(case_id),
                    json!(version),
                    json!(payload),
                    json!(now),
                ],
            )
            .map_err(biz)?;
            bind_values(
                sqlx::query(AssertSqlSafe(numbered(&plan.sql))),
                &plan.values,
            )
            .execute(&mut *connection)
            .await?;
            Ok(())
        })
    }
}

struct TestPurchase;

impl LifecyclePurchasePort<LifecycleError> for TestPurchase {
    fn holding_locks<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move { Ok(()) })
    }

    fn company_locks<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move { Ok(()) })
    }

    fn check_and_prime<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _case_id: &'a str,
        _outgoing: bool,
    ) -> LifecycleFuture<'a, PurchaseStarted, LifecycleError> {
        Box::pin(async move {
            Ok(PurchaseStarted {
                boundary_key: "test-boundary".to_owned(),
                state: Value::Null,
            })
        })
    }

    fn finish_boundary<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _started: &'a PurchaseStarted,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move { Ok(()) })
    }
}

struct TestProject;

impl LifecycleProjectWorkerPort<LifecycleError> for TestProject {
    fn target<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _now: i64,
    ) -> LifecycleFuture<'a, Option<ProjectWorkerTarget>, LifecycleError> {
        Box::pin(async move { Ok(None) })
    }

    fn source_locks<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move { Ok(()) })
    }

    fn prepare<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _target: &'a ProjectWorkerTarget,
    ) -> LifecycleFuture<'a, ProjectJobStarted, LifecycleError> {
        Box::pin(async move {
            Ok(ProjectJobStarted {
                state: Value::Null,
            })
        })
    }

    fn finish<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _started: &'a ProjectJobStarted,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move { Ok(()) })
    }
}

struct TestFinance;

impl LifecycleFinanceFlushPort<LifecycleError> for TestFinance {
    fn flush<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
    ) -> LifecycleFuture<'a, (), LifecycleError> {
        Box::pin(async move { Ok(()) })
    }
}

struct TestOrgDrafts;

impl LifecycleOrgDraftsPort for TestOrgDrafts {
    fn drain<'a>(
        &'a self,
        _pool: DatabasePool,
        _now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<u32, BusinessError>> + Send + 'a>> {
        Box::pin(async move { Ok(0) })
    }
}

fn test_ports() -> Arc<LifecycleDrainPorts> {
    Arc::new(LifecycleDrainPorts {
        identity: Arc::new(TestIdentity),
        organization: Arc::new(TestOrganization),
        workflow: Arc::new(TestWorkflow),
        purchase: Arc::new(TestPurchase),
        project: Arc::new(TestProject),
        finance: Arc::new(TestFinance),
        org_drafts: Arc::new(TestOrgDrafts),
    })
}

async fn setup(pool: &DatabasePool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,merged_into_id,created_by,created_at,updated_at) VALUES
           ('person-happy','user-happy','company','Happy','TH','active',NULL,'fixture',0,0),
           ('person-bad','user-bad','company','Bad','TH','active',NULL,'fixture',0,0);
         INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,created_by,created_at,updated_at) VALUES
           ('eng-happy','person-happy','company','branch','department','employee','salaried','active','2020-01-01',NULL,'Engineer','THB','fixture',0,0),
           ('eng-bad','person-bad','company','branch','department','employee','salaried','active','2020-01-01',NULL,'Engineer','THB','fixture',0,0);
         INSERT INTO employees(id,user_id,company_id,branch_id,display_name,status,created_at,department_id,person_id) VALUES
           ('emp-happy','user-happy','company','branch','Happy','active',0,'department','person-happy');
         INSERT INTO people_lifecycle_cases(id,company_id,person_id,engagement_id,kind,status,version,effective_at,package_id,package_revision,attempts,next_attempt_at,definition,review_snapshot,authorizing_assignment_id,created_by,updated_at) VALUES
           ('case-bad','company','person-ghost','eng-bad','offboarding','scheduled',1,1699999998000,NULL,NULL,0,0,'{\"positionId\":null,\"managerPersonId\":null,\"acceptRecommendedPay\":false,\"acceptRecommendedLeave\":false,\"timezone\":\"Asia/Bangkok\",\"reason\":\"resigned after notice\",\"lastWorkingDate\":null}'::jsonb,'{}'::jsonb,NULL,'hr-user',0),
           ('case-happy','company','person-happy','eng-happy','offboarding','scheduled',3,1699999999000,NULL,NULL,0,0,'{\"positionId\":null,\"managerPersonId\":null,\"acceptRecommendedPay\":false,\"acceptRecommendedLeave\":false,\"timezone\":\"Asia/Bangkok\",\"reason\":\"resigned after notice\",\"lastWorkingDate\":\"2023-11-01\"}'::jsonb,'{}'::jsonb,NULL,'hr-user',0)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn scalar_text(pool: &DatabasePool, sql: &'static str) -> String {
    let mut connection = pool.raw().acquire().await.unwrap();
    let row = sqlx::query(sql)
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    row.try_get::<String, _>(0).unwrap_or_default()
}

async fn scalar_int(pool: &DatabasePool, sql: &'static str) -> i64 {
    let mut connection = pool.raw().acquire().await.unwrap();
    let row = sqlx::query(sql)
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    if let Ok(value) = row.try_get::<i64, _>(0) {
        return value;
    }
    row.try_get::<i32, _>(0).map(i64::from).unwrap_or(0)
}

#[tokio::test]
async fn drain_applies_offboarding_isolates_failure_and_replays_empty() {
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        let processed = drain_people_lifecycle(
            pool.clone(),
            NOW,
            LifecycleClaimMode::Disabled,
            test_ports(),
        )
        .await
        .unwrap();
        assert_eq!(processed, 1);
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT status FROM people_lifecycle_cases WHERE id='case-happy'"
            )
            .await,
            "completed"
        );
        assert_eq!(
            scalar_int(
                &pool,
                "SELECT version FROM people_lifecycle_cases WHERE id='case-happy'"
            )
            .await,
            4
        );
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT status FROM hr_engagements WHERE id='eng-happy'"
            )
            .await,
            "ended"
        );
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT end_date FROM hr_engagements WHERE id='eng-happy'"
            )
            .await,
            "2023-11-01"
        );
        assert_eq!(
            scalar_text(&pool, "SELECT status FROM employees WHERE id='emp-happy'").await,
            "inactive"
        );
        assert_eq!(
            scalar_int(
                &pool,
                "SELECT count(*) FROM iam_audit WHERE id='applied-case-happy'"
            )
            .await,
            1
        );
        assert_eq!(
            scalar_int(
                &pool,
                "SELECT count(*) FROM outbox_events WHERE id='event-applied-case-happy'"
            )
            .await,
            1
        );
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT status FROM people_lifecycle_cases WHERE id='case-bad'"
            )
            .await,
            "scheduled"
        );
        assert_eq!(
            scalar_int(
                &pool,
                "SELECT attempts FROM people_lifecycle_cases WHERE id='case-bad'"
            )
            .await,
            1
        );
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT last_error FROM people_lifecycle_cases WHERE id='case-bad'"
            )
            .await,
            "LIFECYCLE_REFERENCE_UNAVAILABLE"
        );
        let replay = drain_people_lifecycle(
            pool.clone(),
            NOW,
            LifecycleClaimMode::Disabled,
            test_ports(),
        )
        .await
        .unwrap();
        assert_eq!(replay, 0);
        assert_eq!(
            scalar_int(
                &pool,
                "SELECT count(*) FROM outbox_events WHERE id='event-applied-case-happy'"
            )
            .await,
            1
        );
    })
    .await;
}

#[tokio::test]
async fn advisory_lock_defers_tick_without_claiming() {
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        let mut holder = pool.raw().acquire().await.unwrap();
        sqlx::query("BEGIN")
            .execute(&mut *holder)
            .await
            .unwrap();
        let acquired: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(821039320)")
            .fetch_one(&mut *holder)
            .await
            .unwrap();
        assert!(acquired);
        let deferred = drain_people_lifecycle(
            pool.clone(),
            NOW,
            LifecycleClaimMode::Disabled,
            test_ports(),
        )
        .await
        .unwrap();
        assert_eq!(deferred, 0);
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT status FROM people_lifecycle_cases WHERE id='case-happy'"
            )
            .await,
            "scheduled"
        );
        sqlx::query("ROLLBACK")
            .execute(&mut *holder)
            .await
            .unwrap();
        drop(holder);
        let processed = drain_people_lifecycle(
            pool.clone(),
            NOW,
            LifecycleClaimMode::Disabled,
            test_ports(),
        )
        .await
        .unwrap();
        assert_eq!(processed, 1);
    })
    .await;
}

#[tokio::test]
async fn drain_applies_inbound_onboarding_and_replays_empty() {
    fixture::with_database(4, |pool| async move {
        setup(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO staff_levels(id,company_id,code,name,rank,active,version,created_at,updated_at) VALUES('level-in','company','L1','Level 1',1,1,1,0,0);
             INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,reports_to_position_id,is_ceo,active,version,created_by,created_at,updated_at) VALUES('pos-in','company','branch','department','Chief','level-in',NULL,1,1,1,'fixture',0,0);
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','hr-role','HR',false,1,'active');
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','hr-role',1,'[]'::jsonb,'[]'::jsonb,'[\"holding\"]'::jsonb,'fixture',0);
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at) VALUES('assign-in','user-in','hr-role','[]','company',NULL,0,1800000000000,NULL);
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,merged_into_id,created_by,created_at,updated_at) VALUES('person-in','user-in','company','Inbound','TH','active',NULL,'fixture',0,0);
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,created_by,created_at,updated_at) VALUES('eng-in','person-in','company','branch','department','employee','salaried','active','2020-01-01',NULL,'Engineer','THB','fixture',0,0);
             INSERT INTO employees(id,user_id,company_id,branch_id,display_name,status,created_at,department_id,person_id) VALUES('emp-in','user-in','company','branch','Inbound','active',0,'department','person-in');
             INSERT INTO people_lifecycle_cases(id,company_id,person_id,engagement_id,kind,status,version,effective_at,package_id,package_revision,attempts,next_attempt_at,definition,review_snapshot,authorizing_assignment_id,created_by,updated_at) VALUES('case-in','company','person-in','eng-in','onboarding','scheduled',1,1699999999000,NULL,NULL,0,0,'{\"positionId\":\"pos-in\",\"managerPersonId\":null,\"acceptRecommendedPay\":false,\"acceptRecommendedLeave\":false,\"timezone\":\"Asia/Bangkok\",\"reason\":\"returning\",\"lastWorkingDate\":null}'::jsonb,'{\"levelId\":\"level-in\",\"positionBranch\":\"branch\",\"positionDepartment\":\"department\",\"engagementVersion\":1}'::jsonb,'assign-in','hr-user',0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let processed = drain_people_lifecycle(
            pool.clone(),
            NOW,
            LifecycleClaimMode::Disabled,
            test_ports(),
        )
        .await
        .unwrap();
        assert_eq!(processed, 2);
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT status FROM people_lifecycle_cases WHERE id='case-in'"
            )
            .await,
            "completed"
        );
        assert_eq!(
            scalar_int(
                &pool,
                "SELECT version FROM people_lifecycle_cases WHERE id='case-in'"
            )
            .await,
            2
        );
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT position_id FROM hr_engagements WHERE id='eng-in'"
            )
            .await,
            "pos-in"
        );
        assert_eq!(
            scalar_text(
                &pool,
                "SELECT level_id FROM hr_engagements WHERE id='eng-in'"
            )
            .await,
            "level-in"
        );
        assert_eq!(
            scalar_int(
                &pool,
                "SELECT count(*) FROM iam_audit WHERE id='applied-case-in'"
            )
            .await,
            1
        );
        assert_eq!(
            scalar_int(
                &pool,
                "SELECT count(*) FROM outbox_events WHERE id='event-applied-case-in'"
            )
            .await,
            1
        );
        let replay = drain_people_lifecycle(
            pool.clone(),
            NOW,
            LifecycleClaimMode::Disabled,
            test_ports(),
        )
        .await
        .unwrap();
        assert_eq!(replay, 0);
        assert_eq!(
            scalar_int(
                &pool,
                "SELECT count(*) FROM outbox_events WHERE id='event-applied-case-in'"
            )
            .await,
            1
        );
    })
    .await;
}
