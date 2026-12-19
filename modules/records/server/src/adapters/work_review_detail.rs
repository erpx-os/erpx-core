//! PostgreSQL adapters for the Records Work review detail ports.
//!
//! The request read reuses the retained scoped `FOR SHARE`
//! employee-request selection (department before branch before
//! holding, serializable caller transaction) plus the detail-only
//! `description`/`impact` columns, and validates the row with the
//! shared source validation. The task read mirrors the retained
//! staff-task read-row fragment (same visibility arms and joined
//! display names) minus the operations-owned project/work purchase
//! fragments; see the crate report for that documented gap.
//!
//! Neither read proves caller visibility beyond its SQL scope: the
//! request read takes the caller's resolved `requestAccess` facts,
//! and the task read's same-person booleans plus Workflow approval /
//! route facts arrive from composition. Missing, foreign and
//! invisible rows fail closed: employee requests as
//! `REQUEST_NOT_FOUND`, tasks as `TASK_NOT_FOUND`, both NotFound.
use crate::domain::employee_request_source::{
    EmployeeRequestRow, EmployeeRequestScope, validate_id, validate_row,
};
use crate::domain::employee_request_work::EmployeeRequestWorkAccess;
use crate::domain::work_review_detail::{
    AttachmentFacts, RequestDetailFacts, RequestDetailRow, TaskApprovalFacts, TaskDetailAccess,
    TaskDetailFacts, TaskDetailRow, request_detail, task_detail,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const ATTACHMENT_LIMIT: usize = 250;

const REQUEST_SELECT: &str = "SELECT id,company_id,branch_id,department_id,kind,category,state,version,\
 evidence_version,items_json,approval_json,title,currency,requester_user_id,created_by,\
 team_id,assignee_user_id,purchase_order_id,updated_at,needed_date,blocked_reason,description,impact \
 FROM employee_requests \
 WHERE company_id=$1 AND id=$2 \
 AND (($4::text IS NOT NULL AND department_id=$4::text) \
   OR ($4::text IS NULL AND $3::text IS NOT NULL AND branch_id=$3::text) \
   OR ($3::text IS NULL AND $4::text IS NULL)) FOR SHARE";

const TASK_SELECT: &str = r#"SELECT t.title,t.description,t.state,t.version,t.completion_note,t.blocked_reason,t.start_approvers_json,t.completion_approvers_json,t.template_id,t.schedule_id,COALESCE(a.legal_name,t.assignee_user_id) assignee_name,COALESCE(c.legal_name,t.creator_user_id) creator_name,p.title project_title,(iam_same_person(t.creator_user_id,$3,t.company_id) OR iam_same_person(p.owner_user_id,$3,t.company_id)) manage,(iam_same_person(t.assignee_user_id,$3,t.company_id) OR iam_same_person(d.delegate_user_id,$3,t.company_id)) assigned
FROM staff_tasks t
LEFT JOIN staff_projects p ON p.id=t.project_id AND p.company_id=t.company_id
LEFT JOIN LATERAL (SELECT sd.id,sd.delegate_user_id,sd.expires_at,sd.reason,sd.version FROM staff_task_delegations sd WHERE sd.task_id=t.id AND sd.company_id=t.company_id AND sd.status='active' AND sd.starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND sd.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint ORDER BY sd.created_at DESC,sd.id DESC LIMIT 1) d ON TRUE
LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) a ON a.user_id=t.assignee_user_id AND a.company_id=t.company_id AND a.merged_into_id IS NULL
LEFT JOIN (SELECT "id","user_id","company_id","legal_name","preferred_name","email","phone","country_code","status","version","created_by","created_at","updated_at","merged_into_id","work_email","work_phone" FROM hr_people) c ON c.user_id=t.creator_user_id AND c.company_id=t.company_id AND c.merged_into_id IS NULL
WHERE t.id=$1 AND t.company_id=$2 AND (iam_same_person(t.creator_user_id,$3,t.company_id) OR iam_same_person(t.assignee_user_id,$4,t.company_id) OR iam_same_person(d.delegate_user_id,$5,t.company_id) OR iam_same_person(p.owner_user_id,$6,t.company_id) OR EXISTS(SELECT 1 FROM staff_project_members pm WHERE pm.project_id=t.project_id AND pm.user_id=$7) OR EXISTS(SELECT 1 FROM erpx_json_each(t.start_approvers_json) WHERE value=$8) OR EXISTS(SELECT 1 FROM erpx_json_each(t.completion_approvers_json) WHERE value=$9) OR EXISTS(SELECT 1 FROM approval_instances ai JOIN approval_steps ast ON ast.instance_id=ai.id WHERE ai.record_type='task' AND ai.record_id=t.id AND ai.company_id=t.company_id AND EXISTS(SELECT 1 FROM (SELECT ast.approver_user_id user_id UNION SELECT value FROM erpx_json_each(COALESCE(ast.approver_pool_json,'[]'))) participant WHERE iam_same_person(participant.user_id,$10,ai.company_id))))"#;

async fn ready(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("RECORDS_REQUEST_SOURCE_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("RECORDS_REQUEST_SOURCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn attachment(row: &sqlx::postgres::PgRow) -> Result<AttachmentFacts, sqlx::Error> {
    Ok(AttachmentFacts {
        id: row.try_get("id")?,
        original_name: row.try_get("original_name")?,
        media_type: row.try_get("media_type")?,
        bytes: row.try_get("bytes")?,
        set_id: None,
        preview_available: false,
    })
}

async fn request_attachments(
    connection: &mut PgConnection,
    request_id: &str,
) -> Result<Vec<AttachmentFacts>, Error> {
    let rows = sqlx::query(
        "SELECT id,original_name,media_type,bytes FROM attachments \
         WHERE owner_type='employee_request' AND owner_id=$1 AND revoked_at IS NULL \
         ORDER BY created_at,id LIMIT 251",
    )
    .bind(request_id)
    .fetch_all(&mut *connection)
    .await?;
    if rows.len() > ATTACHMENT_LIMIT {
        return Err(PersistenceError::new("RECORDS_WORK_REVIEW_ATTACHMENT_LIMIT").into());
    }
    rows.iter()
        .map(attachment)
        .collect::<Result<_, _>>()
        .map_err(Into::into)
}

async fn task_attachments(
    connection: &mut PgConnection,
    task_id: &str,
) -> Result<Vec<AttachmentFacts>, Error> {
    let rows = sqlx::query(
        "SELECT id,original_name,media_type,bytes FROM attachments \
         WHERE owner_type='staff_task' AND owner_id=$1 AND revoked_at IS NULL \
         ORDER BY created_at,id LIMIT 251",
    )
    .bind(task_id)
    .fetch_all(&mut *connection)
    .await?;
    if rows.len() > ATTACHMENT_LIMIT {
        return Err(PersistenceError::new("RECORDS_WORK_REVIEW_ATTACHMENT_LIMIT").into());
    }
    rows.iter()
        .map(attachment)
        .collect::<Result<_, _>>()
        .map_err(Into::into)
}

/// Read the Work review request detail facts for one employee request
/// on the caller's serializable connection.
///
/// `scope` is the selected-work scope (department before branch
/// before holding); missing, foreign and out-of-selection rows fail
/// with Business `REQUEST_NOT_FOUND` (NotFound) and malformed rows
/// with `REQUEST_SOURCE_INVALID` (Unavailable), exactly as the
/// shared source read. `access` is the caller's resolved
/// `requestAccess` projection on this same connection; a binding
/// that cannot prove visibility must not call this read (the
/// retained detail refuses invisible rows before deriving actions).
/// Evidence attachments are read live (the retained review detail
/// always includes evidence).
pub async fn read_work_review_request_detail(
    connection: &mut PgConnection,
    scope: &EmployeeRequestScope,
    id: &str,
    access: &EmployeeRequestWorkAccess,
) -> Result<RequestDetailFacts, Error> {
    ready(connection).await?;
    validate_id(id)?;
    let row = sqlx::query(REQUEST_SELECT)
        .bind(&scope.company_id)
        .bind(id)
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "REQUEST_NOT_FOUND",
            "Request not found.",
        )
        .into());
    };
    let source = EmployeeRequestRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        kind: row.try_get("kind")?,
        category: row.try_get("category")?,
        state: row.try_get("state")?,
        version: row.try_get("version")?,
        evidence_version: row.try_get("evidence_version")?,
        items_json: row.try_get("items_json")?,
        approval_json: row.try_get("approval_json")?,
        title: row.try_get("title")?,
        currency: row.try_get("currency")?,
        requester_user_id: row.try_get("requester_user_id")?,
        created_by: row.try_get("created_by")?,
        team_id: row.try_get("team_id")?,
        assignee_user_id: row.try_get("assignee_user_id")?,
        purchase_order_id: row.try_get("purchase_order_id")?,
        updated_at: row.try_get("updated_at")?,
        needed_date: row.try_get("needed_date")?,
        blocked_reason: row.try_get("blocked_reason")?,
    };
    validate_row(&source, scope)?;
    let detail_row = RequestDetailRow {
        source,
        description: row.try_get("description")?,
        impact: row.try_get("impact")?,
    };
    let attachments = request_attachments(connection, id).await?;
    Ok(request_detail(&detail_row, access, attachments)?)
}

/// Read the Work review task detail facts for one staff task on the
/// caller's serializable connection.
///
/// Visibility mirrors the retained task read row: same-person
/// creator, assignee, active delegate or project owner, project
/// membership, listed start/completion approvers, or approval-step
/// participation. Any other actor (or a missing/foreign task) fails
/// with Business `TASK_NOT_FOUND` (NotFound). `approval` carries the
/// Workflow-owned approval view, decision flag and route blockers
/// resolved by composition on this same connection. The retained
/// readable-source-post guard and the project/work purchase
/// fragments are not applied here; both stay documented composition
/// duties (see the crate report).
pub async fn read_work_review_task_detail(
    connection: &mut PgConnection,
    company_id: &str,
    actor_user_id: &str,
    id: &str,
    approval: TaskApprovalFacts,
) -> Result<TaskDetailFacts, Error> {
    ready(connection).await?;
    let row = sqlx::query(TASK_SELECT)
        .bind(id)
        .bind(company_id)
        .bind(actor_user_id)
        .bind(actor_user_id)
        .bind(actor_user_id)
        .bind(actor_user_id)
        .bind(actor_user_id)
        .bind(actor_user_id)
        .bind(actor_user_id)
        .bind(actor_user_id)
        .fetch_optional(&mut *connection)
        .await?;
    let Some(row) = row else {
        return Err(
            BusinessError::new(FailureKind::NotFound, "TASK_NOT_FOUND", "Task not found.").into(),
        );
    };
    let detail_row = TaskDetailRow {
        title: row.try_get("title")?,
        creator_name: row.try_get("creator_name")?,
        state: row.try_get("state")?,
        version: row.try_get("version")?,
        description: row.try_get("description")?,
        assignee_name: row.try_get("assignee_name")?,
        project_title: row.try_get("project_title")?,
        completion_note: row.try_get("completion_note")?,
        blocked_reason: row.try_get("blocked_reason")?,
        start_approvers_json: row.try_get("start_approvers_json")?,
        completion_approvers_json: row.try_get("completion_approvers_json")?,
        template_id: row.try_get("template_id")?,
        schedule_id: row.try_get("schedule_id")?,
    };
    let access = TaskDetailAccess {
        manage: row.try_get("manage")?,
        assigned: row.try_get("assigned")?,
    };
    let attachments = task_attachments(connection, id).await?;
    Ok(task_detail(&detail_row, access, approval, attachments)?)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::domain::work_review_detail::TaskApprovalFacts;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    fn scope() -> EmployeeRequestScope {
        EmployeeRequestScope {
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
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
             ('branch-1','branch','one','Branch One','company','branch-1'),\
             ('dept-1','department','dept-one','Dept One','company','branch-1');\
             INSERT INTO employee_requests(id,company_id,branch_id,department_id,kind,category,title,description,impact,state,version,evidence_version,items_json,approval_json,currency,needed_date,blocked_reason,requester_user_id,created_by,created_at,updated_at) VALUES \
             ('req-1','company','branch-1','dept-1','purchase','purchasing','Cables','Need cables','urgent','in_progress',2,1,'[{\"description\":\"Cable\",\"quantity\":\"2\"}]','{\"decision\":\"approved\"}','THB','2026-11-10',NULL,'requester-1','creator-1',10,111);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at) VALUES \
             ('person-creator','creator-1','company','Creator One','TH','creator-1',1,1),\
             ('person-handler','handler-1','company','Handler One','TH','creator-1',1,1),\
             ('person-outsider','outsider-1','company','Outsider One','TH','creator-1',1,1);\
             INSERT INTO staff_projects(id,company_id,title,owner_user_id,created_at,updated_at) VALUES \
             ('project-1','company','Pump overhaul','owner-1',1,1);\
             INSERT INTO staff_tasks(id,company_id,branch_id,department_id,title,description,creator_user_id,assignee_user_id,due_at,project_id,state,version,created_at,updated_at) VALUES \
             ('task-1','company','branch-1','dept-1','Fix pump','Pump desc','creator-1','handler-1',1000,'project-1','ready',2,10,222);\
             INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) VALUES \
             ('upload-req','employee_request','req-1','request_evidence','quote.pdf','application/pdf',42,'stage-req','ready','creator-1',9999,10,10),\
             ('upload-task','staff_task','task-1','evidence','photo.jpg','image/jpeg',84,'stage-task','ready','creator-1',9999,20,20),\
             ('upload-rev','staff_task','task-1','evidence','gone.jpg','image/jpeg',1,'stage-rev','ready','creator-1',9999,30,30);\
             INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at) VALUES \
             ('att-req','upload-req','employee_request','req-1','request_evidence','key-req',1,'quote.pdf','application/pdf',42,'sum-req','creator-1',10),\
             ('att-task','upload-task','staff_task','task-1','evidence','key-task',1,'photo.jpg','image/jpeg',84,'sum-task','handler-1',20),\
             ('att-revoked','upload-rev','staff_task','task-1','evidence','key-rev',1,'gone.jpg','image/jpeg',1,'sum-rev','handler-1',30);\
             UPDATE attachments SET revoked_at=40 WHERE id='att-revoked';",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn work_review_details_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();

            // Request detail: retained row + derived actions + evidence.
            let access = EmployeeRequestWorkAccess {
                assigned: true,
                team: true,
                member_is_lead: false,
                ..Default::default()
            };
            let detail =
                read_work_review_request_detail(&mut transaction, &scope(), "req-1", &access)
                    .await
                    .unwrap();
            assert_eq!(detail.kind, "purchase");
            assert_eq!(detail.title, "Cables");
            assert_eq!(detail.description, "Need cables");
            assert_eq!(detail.impact, "urgent");
            assert_eq!(detail.currency, "THB");
            assert_eq!(detail.version, 2);
            assert_eq!(detail.items.len(), 1);
            assert_eq!(detail.items[0].description, "Cable");
            assert_eq!(detail.attachments.len(), 1);
            assert_eq!(detail.attachments[0].id, "att-req");
            assert_eq!(detail.attachments[0].bytes, 42);
            assert!(detail.actions.contains(&"link-order".to_owned()));

            // Missing request stays an explicit NotFound.
            match read_work_review_request_detail(
                &mut transaction,
                &scope(),
                "req-missing",
                &access,
            )
            .await
            .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "REQUEST_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Task detail for the assignee: joined names, project
            // title, live attachments only, retained ready actions.
            let task = read_work_review_task_detail(
                &mut transaction,
                "company",
                "handler-1",
                "task-1",
                TaskApprovalFacts::default(),
            )
            .await
            .unwrap();
            assert_eq!(task.title, "Fix pump");
            assert_eq!(task.creator_name, "Creator One");
            assert_eq!(task.assignee_name, "Handler One");
            assert_eq!(task.project_title.as_deref(), Some("Pump overhaul"));
            assert_eq!(task.attachments.len(), 1);
            assert_eq!(task.attachments[0].id, "att-task");
            assert_eq!(task.permitted_actions, ["complete", "start"]);

            // The creator manages configuration (edit on draft only,
            // so a ready task yields no manage actions).
            let creator = read_work_review_task_detail(
                &mut transaction,
                "company",
                "creator-1",
                "task-1",
                TaskApprovalFacts::default(),
            )
            .await
            .unwrap();
            assert!(creator.permitted_actions.is_empty());

            // An unrelated actor cannot see the task at all.
            match read_work_review_task_detail(
                &mut transaction,
                "company",
                "outsider-1",
                "task-1",
                TaskApprovalFacts::default(),
            )
            .await
            .unwrap_err()
            {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "TASK_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
