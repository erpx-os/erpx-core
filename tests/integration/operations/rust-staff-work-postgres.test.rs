//! Actual Staff Work owner commands and bounded reads over migrated PostgreSQL.
#![allow(dead_code)]
#[path = "../../support/operations/rust-operations-database.rs"]
mod fixture;
use erpx_operations_server::public::staff_tasks::{
    AlertPlan, ApprovalView, MAX_LIST, PgStaffTaskSources, PgStaffTasks, PostFact, ProjectFact,
    RouteFact,
    SaveTaskCommand, SaveTaskPlan, StaffTaskActor, StaffTaskFactDelegates, StaffTaskFuture,
    StaffTaskRepository, TaskReceipt, TaskScope, TransitionTaskCommand, TransitionTaskPlan,
    fingerprint_json, list_tasks, lock_staff_task_sources, plan_transition, staff_task_work_rows,
    task_detail, transition_task,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::CommandKey;
use std::sync::atomic::{AtomicI64, Ordering};

static NOW: AtomicI64 = AtomicI64::new(1_790_000_000_000);

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

async fn serializable(pool: &DatabasePool) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = pool.raw().begin().await.unwrap();
    sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

fn actor() -> StaffTaskActor {
    StaffTaskActor {
        user_id: "creator".into(),
        assignment_id: "assignment-creator".into(),
        company_id: "company".into(),
        branch_id: Some("branch".into()),
        department_id: Some("department".into()),
        permissions: vec!["records.read".into(), "records.write".into()],
        modules: vec!["operations".into()],
        expires_at: 9_999_999_999_999,
    }
}

fn save_plan(key: &str, now: i64) -> SaveTaskPlan {
    let input = SaveTaskCommand {
        title: "Inspect deliveries".into(),
        description: "Check the receiving log".into(),
        assignee_user_id: "worker".into(),
        project_id: None,
        start_approvers: Vec::new(),
        completion_approvers: Vec::new(),
        due_at: Some("2026-10-01T02:00:00Z".into()),
        expected_version: 1,
        reason: String::new(),
        source: None,
    };
    SaveTaskPlan {
        key: CommandKey::new(key).unwrap(),
        operation: "task.create".into(),
        record_id: "task-1".into(),
        company_id: "company".into(),
        branch_id: Some("branch".into()),
        department_id: Some("department".into()),
        actor_id: "creator".into(),
        creator_user_id: "creator".into(),
        assignment_id: "assignment-creator".into(),
        input,
        due_at: Some(1_790_820_000_000),
        state: "ready".into(),
        version: 1,
        revision: false,
        now,
        request_fingerprint: "task.create\ntask-1\n{}".into(),
        receipt: TaskReceipt::new("task-1", "ready", 1),
        authority_branch_id: Some("branch".into()),
        authority_department_id: Some("department".into()),
        template_id: None,
        template_version: None,
        schedule_id: None,
        occurrence_at: None,
        blocked_reason: None,
        notification: None,
        creator_notification: None,
        insert_only: false,
        write_ledger: true,
    }
}

#[allow(clippy::drop_non_drop)]
#[tokio::test]
async fn creates_transitions_and_replays_staff_tasks_with_a_ledger() {
    fixture::with_staff_work_database(2, |holding| async move {
        migrate(&holding).await;
        let now = NOW.load(Ordering::SeqCst);
        let mut tx = serializable(&holding).await;
        lock_staff_task_sources(&mut tx).await.unwrap();
        let mut repository = PgStaffTasks::new(&mut tx);
        let created = repository.save(save_plan("key-create", now)).await.unwrap();
        assert_eq!(created, TaskReceipt::new("task-1", "ready", 1));

        let stored = repository
            .stored_receipt("key-create")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.operation, "task.create");
        assert_eq!(stored.company_id, "company");
        assert_eq!(stored.branch_id.as_deref(), Some("branch"));
        assert_eq!(stored.actor_id, "creator");

        let row = repository
            .task(&actor(), "task-1", now)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.state, "ready");
        assert_eq!(row.version, 1);
        assert_eq!(row.due_at, Some(1_790_820_000_000));

        let input = TransitionTaskCommand {
            action: erpx_operations_server::public::staff_tasks::TaskAction::Start,
            expected_version: 1,
            note: String::new(),
            attachment_set_ids: Vec::new(),
        };
        let facts = erpx_operations_server::public::staff_tasks::TaskAccessFacts {
            same_assignee: true,
            ..Default::default()
        };
        let plan = plan_transition(&row, &input, &facts, None, None).unwrap();
        let transitioned = repository
            .transition(TransitionTaskPlan {
                key: CommandKey::new("key-start").unwrap(),
                operation: "task.start".into(),
                record_id: "task-1".into(),
                company_id: "company".into(),
                branch_id: row.branch_id.clone(),
                department_id: row.department_id.clone(),
                actor_id: "creator".into(),
                assignment_id: "assignment-creator".into(),
                input,
                row,
                plan,
                now,
                request_fingerprint: "task.start\ntask-1\n{}".into(),
                receipt: TaskReceipt::new("task-1", "in_progress", 2),
            })
            .await
            .unwrap();
        assert_eq!(transitioned, TaskReceipt::new("task-1", "in_progress", 2));
        let row = repository
            .task(&actor(), "task-1", now)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.state, "in_progress");
        assert_eq!(row.version, 2);
        let tasks = repository.list(&actor(), None).await.unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].id, "task-1");
        drop(repository);

        let audit: i64 =
            sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE record_id='task-1'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        let outbox: i64 =
            sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE aggregate_id='task-1'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!((audit, outbox), (2, 2));
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn rejects_a_replayed_key_with_a_different_fingerprint() {
    fixture::with_staff_work_database(1, |holding| async move {
        migrate(&holding).await;
        let now = NOW.load(Ordering::SeqCst);
        let mut tx = serializable(&holding).await;
        lock_staff_task_sources(&mut tx).await.unwrap();
        let mut repository = PgStaffTasks::new(&mut tx);
        repository.save(save_plan("key-create", now)).await.unwrap();
        let mut retry = save_plan("key-create", now);
        retry.request_fingerprint = "task.create\ntask-1\n{\"title\":\"other\"}".into();
        let error = repository.save(retry).await.unwrap_err();
        assert!(
            matches!(
                error,
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                    erpx_platform_shared_server::public::BusinessError {
                        code: "IDEMPOTENCY_CONFLICT",
                        ..
                    }
                )
            ),
            "a key may never commit a second request"
        );
        tx.rollback().await.unwrap();
    })
    .await;
}

/// A repository lending its unit to the source port proves cross-owner facts
/// resolve inside the same serializable transaction: the delegate can see the
/// uncommitted owner row the repository just wrote.
struct SameUnitDelegates;

impl StaffTaskFactDelegates for SameUnitDelegates {
    fn same_person<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a StaffTaskActor,
        user_id: &'a str,
    ) -> StaffTaskFuture<'a, bool, erpx_platform_shared_server::public::BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Ok(false);
            };
            let visible: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM staff_tasks WHERE id='task-1' AND company_id=$1",
            )
            .bind(&actor.company_id)
            .fetch_one(&mut *connection)
            .await
            .unwrap();
            Ok(visible == 1 && actor.user_id == user_id)
        })
    }
}

#[tokio::test]
async fn sources_resolve_facts_inside_the_repository_unit() {
    fixture::with_staff_work_database(2, |holding| async move {
        migrate(&holding).await;
        let now = NOW.load(Ordering::SeqCst);
        let mut tx = serializable(&holding).await;
        lock_staff_task_sources(&mut tx).await.unwrap();
        let mut repository = PgStaffTasks::new(&mut tx);
        repository.save(save_plan("key-unit", now)).await.unwrap();
        let mut sources = PgStaffTaskSources::new(SameUnitDelegates);
        let rows = list_tasks(&actor(), &mut repository, &mut sources, None, now)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "task-1");
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn alerts_are_deduplicated_by_owner_notification_identity() {
    fixture::with_staff_work_database(1, |holding| async move {
        migrate(&holding).await;
        let now = NOW.load(Ordering::SeqCst);
        sqlx::raw_sql(
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,\
             assignee_user_id,due_at,state,version,created_at,updated_at) VALUES\
             ('task-alert','company','branch','department','Review receiving exception','creator',\
              'assignee',1790000000000,'ready',1,0,0);",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        let mut tx = serializable(&holding).await;
        lock_staff_task_sources(&mut tx).await.unwrap();
        let mut repository = PgStaffTasks::new(&mut tx);
        let rows = repository.alert_rows(now, 86_400_000).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "task-alert");
        let plan = AlertPlan {
            company_id: rows[0].company_id.clone(),
            task_id: rows[0].id.clone(),
            user_id: rows[0].assignee_user_id.clone(),
            message: "Task due within 24 hours: Review receiving exception.".into(),
            phase: "due-soon",
            version: rows[0].version,
            now,
        };
        assert!(repository.stage_alert(plan.clone()).await.unwrap());
        assert!(
            !repository.stage_alert(plan).await.unwrap(),
            "the same task/version/user alert is emitted once"
        );
        tx.rollback().await.unwrap();
    })
    .await;
}

struct WorkDelegates;

impl StaffTaskFactDelegates for WorkDelegates {
    fn same_person<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a StaffTaskActor,
        user_id: &'a str,
    ) -> StaffTaskFuture<'a, bool, erpx_platform_shared_server::public::BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Ok(actor.user_id == user_id);
            };
            Ok(sqlx::query_scalar::<_, bool>("SELECT iam_same_person($1, $2, $3)")
                .bind(user_id)
                .bind(&actor.user_id)
                .bind(&actor.company_id)
                .fetch_one(&mut *connection)
                .await
                .unwrap())
        })
    }

    fn project<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _company_id: &'a str,
        project_id: &'a str,
    ) -> StaffTaskFuture<'a, Option<ProjectFact>, erpx_platform_shared_server::public::BusinessError>
    {
        Box::pin(async move {
            Ok(match project_id {
                "proj-1" => Some(ProjectFact {
                    owner_user_id: "proj-owner".into(),
                    title: "Website relaunch".into(),
                }),
                _ => None,
            })
        })
    }

    fn approval_view<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a StaffTaskActor,
        _task: &'a erpx_operations_server::public::staff_tasks::TaskRow,
    ) -> StaffTaskFuture<'a, ApprovalView, erpx_platform_shared_server::public::BusinessError> {
        Box::pin(async move {
            Ok(ApprovalView {
                state: "pending".into(),
                phase: Some("start".into()),
                can_decide: actor.user_id == "approver",
                blocked_reason: None,
                steps: serde_json::json!([
                    {"state": "pending", "approverName": "Olga Approver"}
                ]),
            })
        })
    }

    fn task_route<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _scope: &'a TaskScope,
        _creator_user_id: &'a str,
        _assignee_user_id: &'a str,
        phase: &'a str,
        _approvers: &'a [String],
        _service_task: bool,
    ) -> StaffTaskFuture<'a, RouteFact, erpx_platform_shared_server::public::BusinessError> {
        Box::pin(async move {
            Ok(RouteFact {
                blocked_reason: (phase == "start").then(|| "Start route blocked".to_owned()),
            })
        })
    }

    fn person_name<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _company_id: &'a str,
        user_id: &'a str,
    ) -> StaffTaskFuture<'a, Option<String>, erpx_platform_shared_server::public::BusinessError>
    {
        Box::pin(async move {
            Ok(match user_id {
                "creator" => Some("Creator Name".into()),
                "worker" => Some("Worker Name".into()),
                _ => None,
            })
        })
    }
}

#[tokio::test]
async fn staff_task_work_rows_scope_actions_and_blocked_over_postgres() {
    fixture::with_staff_work_database(2, |holding| async move {
        migrate(&holding).await;
        sqlx::raw_sql(
            "INSERT INTO staff_projects(id,company_id,title,owner_user_id,version,created_at,updated_at) VALUES\
             ('proj-1','company','Website relaunch','proj-owner',1,0,0);\
             INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,\
             assignee_user_id,due_at,project_id,start_approvers_json,completion_approvers_json,state,version,created_at,updated_at) VALUES\
             ('task-own','company','branch','department','Own ready task','creator','creator',1790000000000,'proj-1','[]','[]','ready',1,0,300),\
             ('task-draft','company','branch','department','Draft task','creator','worker',1790000000000,NULL,'[\"approver\"]','[]','draft',1,0,200),\
             ('task-done','company','branch','department','Done task','other','creator',1790000000000,NULL,'[]','[]','completed',1,0,100);",
        )
        .execute(holding.raw())
        .await
        .unwrap();

        let mut tx = serializable(&holding).await;
        lock_staff_task_sources(&mut tx).await.unwrap();
        let mut repository = PgStaffTasks::new(&mut tx);
        let mut sources = PgStaffTaskSources::new(WorkDelegates);
        let now = NOW.load(Ordering::SeqCst);
        let rows = staff_task_work_rows(&actor(), &mut repository, &mut sources, now)
            .await
            .unwrap();
        let by_id = |id: &str| rows.iter().find(|row| row.id == id).unwrap().clone();
        assert_eq!(rows.len(), 3);
        let own = by_id("task-own");
        assert_eq!(own.assignee_name, "Creator Name");
        assert_eq!(own.project_title.as_deref(), Some("Website relaunch"));
        assert!(own.permitted_actions.iter().any(|action| action == "start"));
        assert!(own.permitted_actions.iter().any(|action| action == "complete"));
        assert_eq!(own.blocked_reason, None);
        // Ordinary tasks have no approval view, hence no current approver.
        assert_eq!(own.current_approver_name, None);
        let draft = by_id("task-draft");
        assert_eq!(draft.current_approver_name.as_deref(), Some("Olga Approver"));
        assert_eq!(draft.blocked_reason.as_deref(), Some("Start route blocked"));
        assert!(draft.permitted_actions.iter().any(|action| action == "edit"));
        assert!(!draft.permitted_actions.iter().any(|action| action == "submit"));
        let done = by_id("task-done");
        assert_eq!(done.state, "completed");
        assert!(done.permitted_actions.is_empty());

        // Denied actors (no records.read) read empty, never an error.
        let mut denied = actor();
        denied.permissions.clear();
        assert!(
            staff_task_work_rows(&denied, &mut repository, &mut sources, now)
                .await
                .unwrap()
                .is_empty()
        );

        tx.rollback().await.unwrap();
    })
    .await;
}

/// Post-source delegate: `post-readable` reads, every other post is
/// unreadable (the retained `readablePost` 404 shape), and route calls are
/// recorded so the `service_task` derivation is observable. A service-task
/// route is blocked, proving the flag reached the Workflow port.
struct PostDelegates {
    routes: Vec<(String, String, bool)>,
}

impl StaffTaskFactDelegates for PostDelegates {
    fn same_person<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a StaffTaskActor,
        user_id: &'a str,
    ) -> StaffTaskFuture<'a, bool, erpx_platform_shared_server::public::BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Ok(actor.user_id == user_id);
            };
            Ok(sqlx::query_scalar::<_, bool>("SELECT iam_same_person($1, $2, $3)")
                .bind(user_id)
                .bind(&actor.user_id)
                .bind(&actor.company_id)
                .fetch_one(&mut *connection)
                .await
                .unwrap())
        })
    }

    fn readable_post<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _actor: &'a StaffTaskActor,
        post_id: &'a str,
    ) -> StaffTaskFuture<
        'a,
        Option<PostFact>,
        erpx_platform_shared_server::public::BusinessError,
    > {
        Box::pin(async move {
            Ok((post_id == "post-readable").then(|| PostFact {
                id: post_id.to_owned(),
                author_id: "author".into(),
            }))
        })
    }

    fn task_route<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _scope: &'a TaskScope,
        _creator_user_id: &'a str,
        assignee_user_id: &'a str,
        phase: &'a str,
        _approvers: &'a [String],
        service_task: bool,
    ) -> StaffTaskFuture<'a, RouteFact, erpx_platform_shared_server::public::BusinessError> {
        Box::pin(async move {
            self.routes
                .push((assignee_user_id.to_owned(), phase.to_owned(), service_task));
            Ok(RouteFact {
                blocked_reason: service_task.then(|| "Service route blocked".to_owned()),
            })
        })
    }

    fn approval_view<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _actor: &'a StaffTaskActor,
        _task: &'a erpx_operations_server::public::staff_tasks::TaskRow,
    ) -> StaffTaskFuture<'a, ApprovalView, erpx_platform_shared_server::public::BusinessError> {
        Box::pin(async move {
            Ok(ApprovalView {
                state: "pending".into(),
                phase: Some("start".into()),
                can_decide: false,
                blocked_reason: None,
                steps: serde_json::json!([]),
            })
        })
    }

    fn attachments<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _actor: &'a StaffTaskActor,
        _task_id: &'a str,
    ) -> StaffTaskFuture<
        'a,
        Vec<erpx_operations_server::public::staff_tasks::AttachmentRow>,
        erpx_platform_shared_server::public::BusinessError,
    > {
        Box::pin(async move { Ok(Vec::new()) })
    }

    fn person_name<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _company_id: &'a str,
        _user_id: &'a str,
    ) -> StaffTaskFuture<'a, Option<String>, erpx_platform_shared_server::public::BusinessError> {
        Box::pin(async move { Ok(None) })
    }
}

#[tokio::test]
async fn work_rows_skip_unreadable_post_tasks_and_derive_service_route_flag() {
    fixture::with_staff_work_database(2, |holding| async move {
        migrate(&holding).await;
        sqlx::raw_sql(
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,\
             assignee_user_id,due_at,start_approvers_json,state,version,created_at,updated_at) VALUES\
             ('task-post-readable','company','branch','department','Post readable','creator','worker-r',1790000000000,'[\"approver\"]','draft',1,0,300),\
             ('task-post-unreadable','company','branch','department','Post unreadable','creator','worker-u',1790000000000,'[\"approver\"]','draft',1,0,200),\
             ('task-plain','company','branch','department','Plain','creator','worker-p',1790000000000,'[\"approver\"]','draft',1,0,100);\
             INSERT INTO social_posts(id,author_id,author_name,company_id,body,state,created_at,updated_at) VALUES\
             ('post-readable','author','Author','company','Readable source post','published',0,0),\
             ('post-unreadable','author','Author','company','Unreadable source post','published',0,0);\
             INSERT INTO social_task_origins(post_id,task_id,source_version,source_hash,created_by,created_at) VALUES\
             ('post-readable','task-post-readable',1,'hash-r','creator',0),\
             ('post-unreadable','task-post-unreadable',1,'hash-u','creator',0);",
        )
        .execute(holding.raw())
        .await
        .unwrap();

        let mut tx = serializable(&holding).await;
        lock_staff_task_sources(&mut tx).await.unwrap();
        let mut repository = PgStaffTasks::new(&mut tx);
        let mut sources = PgStaffTaskSources::new(PostDelegates { routes: Vec::new() });
        let now = NOW.load(Ordering::SeqCst);
        let rows = staff_task_work_rows(&actor(), &mut repository, &mut sources, now)
            .await
            .unwrap();
        let ids: Vec<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert!(ids.contains(&"task-post-readable"), "readable post kept: {ids:?}");
        assert!(ids.contains(&"task-plain"), "plain task kept: {ids:?}");
        assert!(
            !ids.contains(&"task-post-unreadable"),
            "unreadable post task skipped exactly as retained listTasks: {ids:?}"
        );
        let readable = rows
            .iter()
            .find(|row| row.id == "task-post-readable")
            .unwrap();
        assert_eq!(
            readable.blocked_reason.as_deref(),
            Some("Service route blocked"),
            "post-sourced draft derives service_task=true at route phase"
        );
        let plain = rows.iter().find(|row| row.id == "task-plain").unwrap();
        assert_eq!(plain.blocked_reason, None, "plain draft derives service_task=false");
        let routes = &sources.delegates().routes;
        assert!(
            routes.contains(&("worker-r".to_owned(), "start".to_owned(), true)),
            "recorded service route for post task: {routes:?}"
        );
        assert!(
            routes.contains(&("worker-p".to_owned(), "start".to_owned(), false)),
            "recorded plain route for plain task: {routes:?}"
        );
        assert!(
            !routes.iter().any(|(assignee, _, _)| assignee == "worker-u"),
            "unreadable task never reaches route phase: {routes:?}"
        );

        // Detail parity (retained getTask): unreadable source refuses with
        // the readablePost 404; readable source reads.
        let error = task_detail(&actor(), &mut repository, &mut sources, "task-post-unreadable", now)
            .await
            .unwrap_err();
        assert!(
            matches!(
                error,
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                    erpx_platform_shared_server::public::BusinessError {
                        code: "POST_NOT_FOUND",
                        ..
                    }
                )
            ),
            "unreadable detail refuses POST_NOT_FOUND: {error:?}"
        );
        let detail = task_detail(&actor(), &mut repository, &mut sources, "task-post-readable", now)
            .await
            .unwrap();
        assert_eq!(detail.task.id, "task-post-readable");
        assert_eq!(detail.task.source_post_id.as_deref(), Some("post-readable"));

        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn project_history_gate_excludes_newer_project_rows_and_preserves_visible_overflow() {
    fixture::with_staff_work_database(2, |holding| async move {
        migrate(&holding).await;
        sqlx::raw_sql(
            "INSERT INTO staff_projects(id,company_id,title,owner_user_id,version,created_at,updated_at) VALUES\
             ('proj-1','company','Website relaunch','proj-owner',1,0,0);\
             INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,\
             assignee_user_id,due_at,project_id,start_approvers_json,completion_approvers_json,state,version,created_at,updated_at) VALUES\
             ('task-visible','company','branch','department','Visible task','creator','worker',1790000000000,NULL,'[]','[]','ready',1,0,0);",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,\
             assignee_user_id,due_at,project_id,start_approvers_json,completion_approvers_json,state,version,created_at,updated_at) \
             SELECT 'task-proj-'||lpad(i::text,3,'0'),'company','branch','department','Project task','creator','worker',1790000000000,'proj-1','[]','[]','ready',1,0,10000+i \
             FROM generate_series($1,$2) AS s(i)",
        )
        .bind(0_i64)
        .bind(MAX_LIST as i64)
        .execute(holding.raw())
        .await
        .unwrap();

        let mut tx = serializable(&holding).await;
        lock_staff_task_sources(&mut tx).await.unwrap();
        let mut repository = PgStaffTasks::new(&mut tx);
        let actor = actor();

        let crowded = repository.list(&actor, None).await.unwrap_err();
        assert!(
            matches!(
                crowded,
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                    erpx_platform_shared_server::public::BusinessError {
                        code: "TASK_LIST_LIMIT",
                        ..
                    }
                )
            ),
            "ungated project history crowds out the ordinary task: {crowded:?}"
        );

        repository.set_project_history(false);
        let rows = repository.list(&actor, None).await.unwrap();
        assert_eq!(rows.len(), 1, "excluded project rows stay out of the ordinary list");
        assert_eq!(rows[0].id, "task-visible");
        assert!(
            repository.list(&actor, Some("proj-1")).await.unwrap().is_empty(),
            "history=false explicit project filter never exposes denied project tasks"
        );

        let connection = repository.connection().unwrap();
        sqlx::query(
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,\
             assignee_user_id,due_at,project_id,start_approvers_json,completion_approvers_json,state,version,created_at,updated_at) \
             SELECT 'task-vis-'||lpad(i::text,3,'0'),'company','branch','department','Visible task','creator','worker',1790000000000,NULL,'[]','[]','ready',1,0,20000+i \
             FROM generate_series($1,$2) AS s(i)",
        )
        .bind(1_i64)
        .bind(MAX_LIST as i64)
        .execute(&mut *connection)
        .await
        .unwrap();

        let overflow = repository.list(&actor, None).await.unwrap_err();
        assert!(
            matches!(
                overflow,
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(
                    erpx_platform_shared_server::public::BusinessError {
                        code: "TASK_LIST_LIMIT",
                        ..
                    }
                )
            ),
            "visible overflow still refuses: {overflow:?}"
        );
        tx.rollback().await.unwrap();
    })
    .await;
}

fn approver_actor() -> StaffTaskActor {
    let mut actor = actor();
    actor.user_id = "approver".into();
    actor.assignment_id = "assignment-approver".into();
    actor
}

struct DecisionDelegates {
    actor_user_id: String,
    actor_assignment_id: String,
    actor_role: String,
}

impl StaffTaskFactDelegates for DecisionDelegates {
    fn same_person<'a>(
        &'a mut self,
        unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a StaffTaskActor,
        user_id: &'a str,
    ) -> StaffTaskFuture<'a, bool, erpx_platform_shared_server::public::BusinessError> {
        Box::pin(async move {
            let Some(connection) = unit else {
                return Ok(actor.user_id == user_id);
            };
            Ok(sqlx::query_scalar::<_, bool>("SELECT iam_same_person($1, $2, $3)")
                .bind(user_id)
                .bind(&actor.user_id)
                .bind(&actor.company_id)
                .fetch_one(&mut *connection)
                .await
                .unwrap())
        })
    }

    fn approval_view<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        actor: &'a StaffTaskActor,
        task: &'a erpx_operations_server::public::staff_tasks::TaskRow,
    ) -> StaffTaskFuture<'a, ApprovalView, erpx_platform_shared_server::public::BusinessError> {
        Box::pin(async move {
            let phase = match task.state.as_str() {
                "completion_approval" => Some("completion".to_owned()),
                "start_approval" => Some("start".to_owned()),
                _ => None,
            };
            let can_decide = task.completion_approvers().is_ok_and(|users| {
                users.iter().any(|user| user == &actor.user_id)
            }) && task.state == "completion_approval";
            Ok(ApprovalView {
                state: "pending".into(),
                phase,
                can_decide,
                blocked_reason: None,
                steps: serde_json::json!([
                    {"state": "pending", "approverName": "Olga Approver"}
                ]),
            })
        })
    }

    fn prepare_decision<'a>(
        &'a mut self,
        _unit: Option<&'a mut sqlx::PgConnection>,
        _key: &'a str,
        task: &'a erpx_operations_server::public::staff_tasks::TaskRow,
        approve: bool,
        _note: &'a str,
        _expected_version: i64,
    ) -> StaffTaskFuture<
        'a,
        erpx_operations_server::public::staff_tasks::DecisionFact,
        erpx_platform_shared_server::public::BusinessError,
    > {
        Box::pin(async move {
            let phase = if task.state == "completion_approval" {
                "completion"
            } else {
                "start"
            };
            let final_decision = approve
                && !self.actor_assignment_id.is_empty()
                && !self.actor_role.is_empty()
                && task
                    .completion_approvers()
                    .is_ok_and(|users| users.iter().any(|user| user == &self.actor_user_id));
            Ok(erpx_operations_server::public::staff_tasks::DecisionFact {
                phase: phase.into(),
                final_decision,
            })
        })
    }
}

#[tokio::test]
async fn decides_staff_task_approval_and_refuses_unauthorized_decision() {
    fixture::with_staff_work_database(2, |holding| async move {
        migrate(&holding).await;
        sqlx::raw_sql(
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,\
             assignee_user_id,due_at,project_id,start_approvers_json,completion_approvers_json,state,version,created_at,updated_at) VALUES\
             ('task-decide','company','branch','department','Decided task','creator','worker',1790000000000,NULL,'[]','[\"approver\"]','completion_approval',2,0,100);",
        )
        .execute(holding.raw())
        .await
        .unwrap();
        let now = NOW.load(Ordering::SeqCst);
        let mut tx = serializable(&holding).await;
        lock_staff_task_sources(&mut tx).await.unwrap();
        let mut repository = PgStaffTasks::new(&mut tx);
        let approver = approver_actor();
        let mut sources = PgStaffTaskSources::new(DecisionDelegates {
            actor_user_id: approver.user_id.clone(),
            actor_assignment_id: approver.assignment_id.clone(),
            actor_role: "manager".into(),
        });
        let input = TransitionTaskCommand {
            action: erpx_operations_server::public::staff_tasks::TaskAction::Approve,
            expected_version: 2,
            note: String::new(),
            attachment_set_ids: Vec::new(),
        };
        let creator = actor();
        let refused = transition_task(
            &creator,
            &mut repository,
            &mut sources,
            "task-decide",
            &input,
            "key-decide",
            now,
        )
        .await
        .unwrap_err();
        match refused {
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => {
                assert_eq!(error.code, "TASK_ACTION_UNAVAILABLE");
            }
            erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
                panic!("unauthorized decision must refuse with a business error")
            }
        }
        let unchanged = repository
            .task(&creator, "task-decide", now)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (unchanged.state.as_str(), unchanged.version),
            ("completion_approval", 2)
        );
        assert!(
            repository
                .stored_receipt("key-decide")
                .await
                .unwrap()
                .is_none()
        );
        let decided = transition_task(
            &approver,
            &mut repository,
            &mut sources,
            "task-decide",
            &input,
            "key-decide",
            now,
        )
        .await
        .unwrap();
        assert_eq!(decided, TaskReceipt::new("task-decide", "completed", 3));
        let readback = repository
            .task(&approver, "task-decide", now)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (readback.state.as_str(), readback.version),
            ("completed", 3)
        );
        let stored = repository
            .stored_receipt("key-decide")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(stored.operation, "task.approve");
        assert_eq!(stored.company_id, "company");
        assert_eq!(stored.branch_id.as_deref(), Some("branch"));
        assert_eq!(stored.department_id.as_deref(), Some("department"));
        assert_eq!(stored.actor_id, "approver");
        assert_eq!(
            stored.request_fingerprint,
            fingerprint_json("task.approve", "task-decide", &input).unwrap()
        );
        let replayed = transition_task(
            &approver,
            &mut repository,
            &mut sources,
            "task-decide",
            &input,
            "key-decide",
            now,
        )
        .await
        .unwrap();
        assert_eq!(replayed, TaskReceipt::new("task-decide", "completed", 3));
        let after_replay = repository
            .task(&approver, "task-decide", now)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            (after_replay.state.as_str(), after_replay.version),
            ("completed", 3)
        );
        let audit: i64 =
            sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE record_id='task-decide'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE aggregate_id='task-decide'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!((audit, outbox), (1, 1));
        let audit_assignment: String = sqlx::query_scalar(
            "SELECT assignment_id FROM audit_events WHERE record_id='task-decide'",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert_eq!(audit_assignment, "assignment-approver");
        tx.rollback().await.unwrap();
    })
    .await;
}
