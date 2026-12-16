//! Operations PG owner read for the Files Staff-task attachment policy.
//!
//! Rust port of the Operations `getTask` composition in
//! `adapters/staff-task-read.ts`: project purchase witness, work
//! purchase witness, then the project+work read-scope fragments
//! spliced into the registered `RD_STAFF_TASK_READ_ROW_FRAG` row read,
//! the readable-post witness when the task hangs from a post, and the
//! `404 TASK_NOT_FOUND` failure when no row is visible — followed by
//! the pure domain `can_attach` verdict. This is the exact shape the
//! Files composition port (`StaffTaskOwnerPort`) binds; the returned
//! [`StaffTaskOwnerFacts`] mirrors the Files scope row field-for-field.
//!
//! Cross-owner facts (both purchase witnesses, both read scopes, the
//! readable-post witness and the same-person access facts) belong to
//! other owners and arrive through [`StaffTaskOwnerDelegates`], whose
//! every method defaults to a named fail-closed refusal — composition
//! mounts only the delegates it can serve from the current owner
//! (crate precedent: [`super::staff_task_sources::StaffTaskFactDelegates`]).
//! Operations itself executes only its registered fragment statement;
//! no cross-owner SQL is copied here. The caller connection must be
//! in a SERIALIZABLE transaction, exactly as the retained `getTask`
//! unit requires.
use crate::adapters::native_operations_read_sql::{
    RD_STAFF_TASK_READ_ROW_FRAG, assembled_fragment_read,
};
use crate::application::staff_tasks::StaffTaskFuture;
use crate::domain::staff_tasks::{StaffTaskActor, TaskAccessFacts, TaskRow, can_attach};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn source_required(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn scope_invalid() -> Error {
    source_required(
        "TASK_OWNER_READ_SCOPE_INVALID",
        "The Staff Work task owner read scope is malformed.",
    )
    .into()
}

/// One caller-supplied read-scope fragment (TypeScript `{where, args}`):
/// fixed SQL text carrying only `?` placeholders, plus the scalar binds
/// in placeholder order. The project fragment carries no binds (the
/// retained TS invariant); the work fragment's binds follow the row
/// read's ten template binds.
#[derive(Clone, Debug, PartialEq)]
pub struct StaffTaskScopeFragment {
    pub sql: String,
    pub binds: Vec<Value>,
}

impl StaffTaskScopeFragment {
    pub fn new(sql: impl Into<String>) -> Self {
        Self {
            sql: sql.into(),
            binds: Vec::new(),
        }
    }

    pub fn with_binds(sql: impl Into<String>, binds: Vec<Value>) -> Self {
        Self {
            sql: sql.into(),
            binds,
        }
    }
}

/// Cross-owner delegates for the Staff-task owner read.
///
/// Composition implements this trait on one per-request adapter that
/// holds the owning Projects, Collaboration and Identity ports. Every
/// method receives the caller's retained unit and defaults to the
/// named fail-closed refusal, so an unmounted source refuses the read
/// instead of fabricating a fact or copying another owner's SQL.
pub trait StaffTaskOwnerDelegates: Send {
    /// Projects purchase witness (TypeScript `projectTaskPurchaseAccess`):
    /// proves the actor's Company may read this project's tasks.
    fn project_purchase_access<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a StaffTaskActor,
        task_id: &'a str,
    ) -> StaffTaskFuture<'a, (), BusinessError> {
        let _ = (unit, actor, task_id);
        Box::pin(async {
            Err(source_required(
                "TASK_PROJECT_PURCHASE_SOURCE_REQUIRED",
                "Staff Work requires the current Projects purchase port, which composition has not mounted.",
            ))
        })
    }

    /// Work purchase witness (TypeScript `workTaskPurchaseAccess`):
    /// proves the actor's Company may read this work task.
    fn work_purchase_access<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a StaffTaskActor,
        task_id: &'a str,
    ) -> StaffTaskFuture<'a, (), BusinessError> {
        let _ = (unit, actor, task_id);
        Box::pin(async {
            Err(source_required(
                "TASK_WORK_PURCHASE_SOURCE_REQUIRED",
                "Staff Work requires the current Work purchase port, which composition has not mounted.",
            ))
        })
    }

    /// Projects read scope (TypeScript `projectTaskReadScope`):
    /// fragment only, never binds.
    fn project_read_scope<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a StaffTaskActor,
    ) -> StaffTaskFuture<'a, StaffTaskScopeFragment, BusinessError> {
        let _ = (unit, actor);
        Box::pin(async {
            Err(source_required(
                "TASK_PROJECT_READ_SCOPE_SOURCE_REQUIRED",
                "Staff Work requires the current Projects read-scope port, which composition has not mounted.",
            ))
        })
    }

    /// Work read scope (TypeScript `workTaskReadScope`): fragment plus
    /// its scalar binds, in placeholder order.
    fn work_read_scope<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a StaffTaskActor,
    ) -> StaffTaskFuture<'a, StaffTaskScopeFragment, BusinessError> {
        let _ = (unit, actor);
        Box::pin(async {
            Err(source_required(
                "TASK_WORK_READ_SCOPE_SOURCE_REQUIRED",
                "Staff Work requires the current Work read-scope port, which composition has not mounted.",
            ))
        })
    }

    /// Collaboration readable-post witness (TypeScript `readablePost`):
    /// proves the actor may currently read the source post.
    fn readable_post<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a StaffTaskActor,
        post_id: &'a str,
    ) -> StaffTaskFuture<'a, (), BusinessError> {
        let _ = (unit, actor, post_id);
        Box::pin(async {
            Err(source_required(
                "TASK_READABLE_POST_SOURCE_REQUIRED",
                "Staff Work requires the current Collaboration readable-post port, which composition has not mounted.",
            ))
        })
    }

    /// Identity same-person facts for `can_attach` (TypeScript
    /// `canAttachTask` via `samePerson`): creator / assignee / active
    /// delegate / project-owner sameness under the current IAM mapping.
    /// `project_owner_id` is the row-read join projection (the retained
    /// TS row carries it beside `TaskRow`).
    fn task_access_facts<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a StaffTaskActor,
        task: &'a TaskRow,
        project_owner_id: Option<&'a str>,
    ) -> StaffTaskFuture<'a, TaskAccessFacts, BusinessError> {
        let _ = (unit, actor, task, project_owner_id);
        Box::pin(async {
            Err(source_required(
                "TASK_ACCESS_FACTS_SOURCE_REQUIRED",
                "Staff Work requires the current Identity same-person port, which composition has not mounted.",
            ))
        })
    }
}

/// The default delegate: every cross-owner fact is absent, so the
/// owner read refuses at the first witness with its named code.
#[derive(Clone, Copy, Debug, Default)]
pub struct FailClosedStaffTaskOwnerDelegates;

impl StaffTaskOwnerDelegates for FailClosedStaffTaskOwnerDelegates {}

/// Files scope-row projection of the owner read, field-for-field the
/// Files `StaffTaskOwnerFacts` contract: the task row's company,
/// branch, department and version, plus the computed `can_attach`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StaffTaskOwnerFacts {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
    pub can_attach: bool,
}

async fn require_serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *connection)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("STAFF_TASK_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Renumber `?` placeholders to `$1..$n` in bind order (template binds
/// first, then the work fragment's, exactly as the spliced statement
/// lays them out).
fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn scalar(value: &Value) -> bool {
    matches!(
        value,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)
    )
}

fn map_task(row: &sqlx::postgres::PgRow) -> Result<TaskRow, sqlx::Error> {
    Ok(TaskRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        title: row.try_get("title")?,
        description: row.try_get("description")?,
        creator_user_id: row.try_get("creator_user_id")?,
        assignee_user_id: row.try_get("assignee_user_id")?,
        due_at: row.try_get::<Option<i64>, _>("due_at")?,
        project_id: row.try_get("project_id")?,
        source_post_id: row.try_get("source_post_id")?,
        start_approvers_json: row.try_get("start_approvers_json")?,
        completion_approvers_json: row.try_get("completion_approvers_json")?,
        state: row.try_get("state")?,
        blocked_reason: row.try_get("blocked_reason")?,
        revision: row.try_get("revision")?,
        version: row.try_get("version")?,
        template_id: row.try_get("template_id")?,
        template_version: row.try_get("template_version")?,
        schedule_id: row.try_get("schedule_id")?,
        occurrence_at: row.try_get("occurrence_at")?,
        completion_note: row.try_get("completion_note")?,
        active_delegation_id: row.try_get("active_delegation_id")?,
        active_delegate_user_id: row.try_get("active_delegate_user_id")?,
        active_delegate_name: row.try_get("active_delegate_name")?,
        active_delegate_expires_at: row.try_get("active_delegate_expires_at")?,
        active_delegate_reason: row.try_get("active_delegate_reason")?,
        active_delegate_version: row.try_get("active_delegate_version")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

/// Read one Staff task for the Files attachment owner port, mirroring
/// TS `getTask` witness order: project purchase, work purchase,
/// project+work read scopes, the registered fragment row read
/// (binds `[task_id, company_id, user_id ×8, …work binds]`), the
/// readable-post witness when the task hangs from a post, then
/// `can_attach` from the delegate's same-person facts. A row the
/// actor cannot see (or a missing task) fails with Business
/// `TASK_NOT_FOUND` (NotFound, "Task not found."); delegate errors
/// propagate unchanged; a malformed scope fragment fails closed with
/// `TASK_OWNER_READ_SCOPE_INVALID` (Unavailable) before any read.
pub async fn read_staff_task_owner<D>(
    connection: &mut PgConnection,
    delegates: &mut D,
    actor: &StaffTaskActor,
    task_id: &str,
) -> Result<StaffTaskOwnerFacts, Error>
where
    D: StaffTaskOwnerDelegates,
{
    require_serializable(&mut *connection).await?;
    delegates
        .project_purchase_access(Some(&mut *connection), actor, task_id)
        .await?;
    delegates
        .work_purchase_access(Some(&mut *connection), actor, task_id)
        .await?;
    let project = delegates
        .project_read_scope(Some(&mut *connection), actor)
        .await?;
    let work = delegates
        .work_read_scope(Some(&mut *connection), actor)
        .await?;
    // Retained TS invariants: the project fragment carries no binds,
    // and every work bind is a scalar (string | number | null | bool).
    if !project.binds.is_empty()
        || project.sql.contains('?')
        || !work.binds.iter().all(scalar)
    {
        return Err(scope_invalid());
    }
    let fragment = format!("({}) AND ({})", project.sql, work.sql);
    let assembled = match assembled_fragment_read(RD_STAFF_TASK_READ_ROW_FRAG, &fragment) {
        Some(Ok(sql)) => sql,
        _ => return Err(scope_invalid()),
    };
    let mut query = sqlx::query(sqlx::AssertSqlSafe(renumber(&assembled)))
        .bind(task_id)
        .bind(&actor.company_id);
    for _ in 0..8 {
        query = query.bind(&actor.user_id);
    }
    for value in &work.binds {
        query = match value {
            Value::Null => query.bind(None::<String>),
            Value::Bool(flag) => query.bind(*flag),
            Value::Number(number) => match number.as_i64() {
                Some(int) => query.bind(int),
                None => query.bind(number.as_f64().unwrap_or(0.0)),
            },
            Value::String(text) => query.bind(text),
            _ => return Err(scope_invalid()),
        };
    }
    let row = query.fetch_optional(&mut *connection).await?;
    let Some(row) = row else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "TASK_NOT_FOUND",
            "Task not found.",
        )
        .into());
    };
    let task = map_task(&row)?;
    if let Some(post_id) = task.source_post_id.as_deref() {
        delegates
            .readable_post(Some(&mut *connection), actor, post_id)
            .await?;
    }
    let project_owner_id: Option<String> = row.try_get("project_owner_id")?;
    let facts = delegates
        .task_access_facts(
            Some(&mut *connection),
            actor,
            &task,
            project_owner_id.as_deref(),
        )
        .await?;
    Ok(StaffTaskOwnerFacts {
        company_id: task.company_id.clone(),
        branch_id: task.branch_id.clone(),
        department_id: task.department_id.clone(),
        version: task.version,
        can_attach: can_attach(&task, &facts)?,
    })
}

#[cfg(test)]
#[path = "../../../../../tests/support/operations/rust-operations-database.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::staff_tasks::TaskAccessFacts;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub delegates: purchases/scopes pass, readable-post and access
    /// facts are configurable, and every call is counted.
    struct Stub {
        facts: TaskAccessFacts,
        readable_ok: bool,
        calls: AtomicUsize,
    }

    impl Stub {
        fn new(facts: TaskAccessFacts) -> Self {
            Self {
                facts,
                readable_ok: true,
                calls: AtomicUsize::new(0),
            }
        }
    }

    impl StaffTaskOwnerDelegates for Stub {
        fn project_purchase_access<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            _actor: &'a StaffTaskActor,
            _task_id: &'a str,
        ) -> StaffTaskFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
        }

        fn work_purchase_access<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            _actor: &'a StaffTaskActor,
            _task_id: &'a str,
        ) -> StaffTaskFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
        }

        fn project_read_scope<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            _actor: &'a StaffTaskActor,
        ) -> StaffTaskFuture<'a, StaffTaskScopeFragment, BusinessError> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(StaffTaskScopeFragment::new("TRUE"))
            })
        }

        fn work_read_scope<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            _actor: &'a StaffTaskActor,
        ) -> StaffTaskFuture<'a, StaffTaskScopeFragment, BusinessError> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(StaffTaskScopeFragment::new("TRUE"))
            })
        }

        fn readable_post<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            _actor: &'a StaffTaskActor,
            post_id: &'a str,
        ) -> StaffTaskFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                if self.readable_ok {
                    assert_eq!(post_id, "post-1");
                    Ok(())
                } else {
                    Err(source_required(
                        "TEST_POST_UNAVAILABLE",
                        "The stub post witness refuses.",
                    ))
                }
            })
        }

        fn task_access_facts<'a>(
            &'a mut self,
            _unit: Option<&'a mut PgConnection>,
            _actor: &'a StaffTaskActor,
            _task: &'a TaskRow,
            _project_owner_id: Option<&'a str>,
        ) -> StaffTaskFuture<'a, TaskAccessFacts, BusinessError> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(self.facts.clone())
            })
        }
    }

    fn actor(user: &str) -> StaffTaskActor {
        StaffTaskActor {
            user_id: user.into(),
            assignment_id: "assignment-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            permissions: vec!["records.read".into()],
            modules: vec!["operations".into()],
            expires_at: 9_999_999_999_999,
        }
    }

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
            "INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,creator_user_id,assignee_user_id,due_at,state,version,created_at,updated_at) VALUES \
             ('task-1','company','branch-1','dept-1','Inspect','creator','worker',0,'in_progress',3,10,10),\
             ('task-draft','company',NULL,NULL,'Draft','creator','worker',0,'draft',1,10,10),\
             ('task-ready','company',NULL,NULL,'Ready','creator','worker',0,'ready',2,10,10),\
             ('task-ready-approved','company',NULL,NULL,'Ready approved','creator','worker',0,'ready',2,10,10),\
             ('task-post','company',NULL,NULL,'Posted','creator','worker',0,'in_progress',5,10,10);\
             UPDATE staff_tasks SET start_approvers_json='[\"approver-1\"]' WHERE id='task-ready-approved';\
             INSERT INTO social_posts(id,company_id,author_id,author_name,body,state,version,created_at,updated_at) VALUES \
             ('post-1','company','creator','Creator','Team update','published',1,1,1);\
             INSERT INTO social_task_origins(post_id,task_id,source_version,source_hash,created_by,created_at) VALUES \
             ('post-1','task-post',1,'hash','creator',10)",
        )
        .execute(pool.raw())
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

    fn facts(partial: TaskAccessFacts) -> TaskAccessFacts {
        partial
    }

    #[tokio::test]
    async fn visible_task_can_attach_matrix_and_scope_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut tx = serializable(&pool).await;

            // in_progress assignee: can_attach, exact scope fields.
            let mut stub = Stub::new(facts(TaskAccessFacts {
                same_assignee: true,
                ..Default::default()
            }));
            let owner = read_staff_task_owner(
                &mut tx,
                &mut stub,
                &actor("worker"),
                "task-1",
            )
            .await
            .unwrap();
            assert_eq!(owner.company_id, "company");
            assert_eq!(owner.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(owner.department_id.as_deref(), Some("dept-1"));
            assert_eq!(owner.version, 3);
            assert!(owner.can_attach);
            // purchases(2) + scopes(2) + facts(1); no post witness.
            assert_eq!(stub.calls.load(Ordering::SeqCst), 5);

            // draft creator: can_attach via configure; draft stranger
            // facts: no attach.
            let mut stub = Stub::new(facts(TaskAccessFacts {
                same_creator: true,
                ..Default::default()
            }));
            let owner = read_staff_task_owner(
                &mut tx,
                &mut stub,
                &actor("creator"),
                "task-draft",
            )
            .await
            .unwrap();
            assert!(owner.can_attach);
            assert_eq!(owner.version, 1);

            let mut stub = Stub::new(facts(TaskAccessFacts::default()));
            let owner = read_staff_task_owner(
                &mut tx,
                &mut stub,
                &actor("creator"),
                "task-draft",
            )
            .await
            .unwrap();
            assert!(!owner.can_attach);

            // ready assignee: ordinary attaches, approval-routed does not.
            let mut stub = Stub::new(facts(TaskAccessFacts {
                same_assignee: true,
                ..Default::default()
            }));
            let owner = read_staff_task_owner(
                &mut tx,
                &mut stub,
                &actor("worker"),
                "task-ready",
            )
            .await
            .unwrap();
            assert!(owner.can_attach);
            let owner = read_staff_task_owner(
                &mut tx,
                &mut stub,
                &actor("worker"),
                "task-ready-approved",
            )
            .await
            .unwrap();
            assert!(!owner.can_attach);

            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn invisible_task_is_task_not_found_and_post_witness_gates() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut tx = serializable(&pool).await;

            // Stranger: no creator/assignee/delegate/project-owner/
            // member/approver match in the row read itself.
            let mut stub = Stub::new(TaskAccessFacts::default());
            match read_staff_task_owner(&mut tx, &mut stub, &actor("stranger"), "task-1")
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "TASK_NOT_FOUND");
                    assert_eq!(error.message, "Task not found.");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            // purchases + scopes ran, facts never reached.
            assert_eq!(stub.calls.load(Ordering::SeqCst), 4);

            // Source-post task: unreadable post refuses before facts.
            let mut refusing = Stub::new(TaskAccessFacts {
                same_assignee: true,
                ..Default::default()
            });
            refusing.readable_ok = false;
            match read_staff_task_owner(&mut tx, &mut refusing, &actor("worker"), "task-post")
                .await
                .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "TEST_POST_UNAVAILABLE");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            // purchases + scopes + post = 5 (facts not reached).
            assert_eq!(refusing.calls.load(Ordering::SeqCst), 5);

            // Readable post: witness passes and facts attach.
            let mut readable = Stub::new(TaskAccessFacts {
                same_assignee: true,
                ..Default::default()
            });
            let owner = read_staff_task_owner(
                &mut tx,
                &mut readable,
                &actor("worker"),
                "task-post",
            )
            .await
            .unwrap();
            assert!(owner.can_attach);
            assert_eq!(owner.version, 5);
            assert_eq!(readable.calls.load(Ordering::SeqCst), 6);

            // Fail-closed delegates refuse at the first witness.
            let mut fail_closed = FailClosedStaffTaskOwnerDelegates;
            match read_staff_task_owner(
                &mut tx,
                &mut fail_closed,
                &actor("worker"),
                "task-1",
            )
            .await
            .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "TASK_PROJECT_PURCHASE_SOURCE_REQUIRED");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }

            tx.rollback().await.unwrap();
        })
        .await;
    }
}
