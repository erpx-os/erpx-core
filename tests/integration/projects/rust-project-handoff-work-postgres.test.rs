#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use erpx_projects_server::public::project_handoff_work::{
    PgProjectHandoffWork, ProjectHandoffWorkActor, ProjectsHandoverPurchase, project_handoff_work,
};
use sqlx::AssertSqlSafe;
use std::sync::Arc;

async fn setup(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO staff_projects(id,company_id,branch_id,department_id,title,description,owner_user_id,lifecycle_status,version,created_at,updated_at) VALUES
           ('project-1','company','branch-1','department-1','Project Alpha','Fixture','owner','active',1,0,0),
           ('project-2','company','branch-2','department-2','Project Beta','Fixture','other-owner','active',1,0,0),
           ('project-3','company',NULL,NULL,'Project Gamma','Fixture','other-owner','active',1,0,0),
           ('project-foreign','foreign',NULL,NULL,'Foreign Project','Fixture','owner','active',1,0,0)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    // Members are inserted while their projects are still active (the
    // closed-members guard); 'head' is a member of project-1/project-2 only.
    sqlx::raw_sql(
        "INSERT INTO staff_project_members(project_id,user_id,added_by,created_at) VALUES
           ('project-1','head','owner',0),
           ('project-2','head','other-owner',0),
           ('project-foreign','head','owner',0)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::raw_sql(AssertSqlSafe(format!(
        "INSERT INTO staff_project_handoffs(id,company_id,project_id,source_project_version,recipient_id,status,version,snapshot_json,snapshot_sha256,evidence,prepared_by,prepared_at,decided_by,decided_at,decision_reason) VALUES
           ('handoff-1','company','project-1',1,'head','pending',1,'{{}}','{}','Evidence','owner',100,NULL,NULL,NULL),
           ('handoff-2','company','project-2',1,'head','accepted',3,'{{}}','{}','Evidence','other-owner',90,'head',200,'Accepted'),
           ('handoff-3','company','project-3',1,'head','pending',1,'{{}}','{}','Evidence','other-owner',300,NULL,NULL,NULL),
           ('handoff-foreign','foreign','project-foreign',1,'head','accepted',1,'{{}}','{}','Evidence','owner',400,'head',500,'Accepted')",
        "a".repeat(64),
        "b".repeat(64),
        "c".repeat(64),
        "d".repeat(64),
    )))
    .execute(pool.raw())
    .await
    .unwrap();
    // The pending handoff freezes project-1 into handoff_pending, as the
    // native structure command leaves it.
    sqlx::raw_sql(
        "UPDATE staff_projects SET lifecycle_status='handoff_pending' WHERE id='project-1'",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn actor(user: &str, permissions: &[&str], modules: &[&str], current: bool) -> ProjectHandoffWorkActor {
    let who = user.to_owned();
    ProjectHandoffWorkActor {
        user_id: user.to_owned(),
        company_id: "company".into(),
        branch_id: Some("branch-9".into()),
        department_id: Some("department-9".into()),
        permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
        modules: modules.iter().map(|value| (*value).to_owned()).collect(),
        current_authority: current,
        same_person: Arc::new(move |value| value == who.as_str()),
    }
}

fn allowed(user: &str) -> ProjectHandoffWorkActor {
    actor(user, &["records.read", "records.write"], &["projects"], true)
}

#[tokio::test]
async fn recipient_and_preparer_see_the_retained_owner_scoped_rows() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();

        // Recipient + member: the pending project-1 handoff and the decided
        // project-2 handoff, newest decision first. The project-3 handoff
        // is excluded: 'head' is neither owner nor member there, even
        // though she is the recipient. Branch/department on the actor do
        // not scope the retained read.
        let head = allowed("head");
        let mut read = PgProjectHandoffWork::new(&mut connection);
        let rows = project_handoff_work(&mut read, &head, None).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "handoff-2");
        assert_eq!(rows[1].id, "handoff-1");

        let pending = rows.iter().find(|row| row.id == "handoff-1").unwrap();
        let shown = pending.presentation(&head);
        assert!(shown.can_act);
        assert_eq!(shown.queue, "todo");
        assert_eq!(shown.title, "Project Alpha");
        assert_eq!(shown.href, "/projects/project-1#project-structure");
        assert_eq!(
            shown.next_action,
            "Review completed project and accept or request correction"
        );
        assert_eq!(shown.relationship, "approval");

        let decided = rows.iter().find(|row| row.id == "handoff-2").unwrap();
        let shown = decided.presentation(&head);
        assert!(!shown.can_act);
        assert_eq!(shown.queue, "completed");
        assert_eq!(shown.updated_at, 200);

        // Preparer + project owner: sees his own pending handoff as
        // waiting/requested, never actionable.
        let owner = allowed("owner");
        let mut read = PgProjectHandoffWork::new(&mut connection);
        let rows = project_handoff_work(&mut read, &owner, None).await.unwrap();
        assert_eq!(rows.len(), 1);
        let shown = rows[0].presentation(&owner);
        assert!(!shown.can_act);
        assert_eq!(shown.queue, "waiting");
        assert_eq!(shown.relationship, "requested");
        assert_eq!(shown.next_action, "Await independent receiving review");
    })
    .await;
}

#[tokio::test]
async fn company_scope_and_deny_to_empty_gates_hold_against_the_database() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();

        // A known user with no recipient/preparer/owner/member relation in
        // this Company sees nothing.
        let stranger = allowed("stranger");
        let mut read = PgProjectHandoffWork::new(&mut connection);
        assert!(
            project_handoff_work(&mut read, &stranger, None)
                .await
                .unwrap()
                .is_empty()
        );

        // Company isolation: the foreign-Company recipient row is invisible
        // from this Company and visible from its own.
        let mut foreign = allowed("head");
        foreign.company_id = "foreign".into();
        let mut read = PgProjectHandoffWork::new(&mut connection);
        let rows = project_handoff_work(&mut read, &foreign, None)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "handoff-foreign");

        // Each deny axis returns empty without an error even though rows
        // exist for this actor.
        for who in [
            actor("head", &["records.write"], &["projects"], true),
            actor("head", &["records.read", "records.write"], &["finance"], true),
            actor("head", &["records.read", "records.write"], &["projects"], false),
        ] {
            let mut read = PgProjectHandoffWork::new(&mut connection);
            assert!(
                project_handoff_work(&mut read, &who, None)
                    .await
                    .unwrap()
                    .is_empty()
            );
        }

        // Purchase without history: no rows; settle-existing=false keeps
        // the rows but redacts action and the todo queue.
        let head = allowed("head");
        let no_history = ProjectsHandoverPurchase {
            new_work: true,
            settle_existing: true,
            history: false,
        };
        let mut read = PgProjectHandoffWork::new(&mut connection);
        assert!(
            project_handoff_work(&mut read, &head, Some(&no_history))
                .await
                .unwrap()
                .is_empty()
        );

        let draining = ProjectsHandoverPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
        };
        let mut read = PgProjectHandoffWork::new(&mut connection);
        let rows = project_handoff_work(&mut read, &head, Some(&draining))
            .await
            .unwrap();
        assert_eq!(rows.len(), 2);
        let pending = rows.iter().find(|row| row.id == "handoff-1").unwrap();
        assert!(!pending.purchase_can_act(&head, Some(&draining)));
        assert_eq!(pending.purchase_queue(&head, Some(&draining)), "waiting");
        let decided = rows.iter().find(|row| row.id == "handoff-2").unwrap();
        assert_eq!(
            decided.purchase_queue(&head, Some(&draining)),
            "completed"
        );
    })
    .await;
}

#[tokio::test]
async fn cross_company_project_reuse_never_leaks_into_either_queue() {
    fixture::with_database(2, |pool| async move {
        setup(&pool).await;
        let mut connection = pool.raw().acquire().await.unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "INSERT INTO staff_project_handoffs(id,company_id,project_id,source_project_version,recipient_id,status,version,snapshot_json,snapshot_sha256,evidence,prepared_by,prepared_at,decided_by,decided_at,decision_reason) VALUES
               ('handoff-foreign-on-local','foreign','project-1',1,'head','accepted',1,'{{}}','{}','Evidence','owner',600,'head',700,'Accepted'),
               ('handoff-local-on-foreign','company','project-foreign',1,'head','accepted',1,'{{}}','{}','Evidence','owner',800,'head',900,'Accepted')",
            "e".repeat(64),
            "f".repeat(64),
        )))
        .execute(&mut *connection)
        .await
        .unwrap();
        let before: i64 = sqlx::query_scalar("SELECT count(*) FROM staff_project_handoffs")
            .fetch_one(&mut *connection)
            .await
            .unwrap();
        assert_eq!(before, 6);

        let head = allowed("head");
        let mut read = PgProjectHandoffWork::new(&mut connection);
        let rows = project_handoff_work(&mut read, &head, None).await.unwrap();
        assert_eq!(rows.len(), 2);
        assert!(
            rows.iter().all(|row| row.id != "handoff-foreign-on-local"
                && row.id != "handoff-local-on-foreign")
        );

        let mut foreign = allowed("head");
        foreign.company_id = "foreign".into();
        let mut read = PgProjectHandoffWork::new(&mut connection);
        let rows = project_handoff_work(&mut read, &foreign, None)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "handoff-foreign");
        assert!(
            rows.iter().all(|row| row.id != "handoff-foreign-on-local"
                && row.id != "handoff-local-on-foreign")
        );

        let after: i64 = sqlx::query_scalar("SELECT count(*) FROM staff_project_handoffs")
            .fetch_one(&mut *connection)
            .await
            .unwrap();
        assert_eq!(after, before);
        let status: String =
            sqlx::query_scalar("SELECT status FROM staff_project_handoffs WHERE id='handoff-1'")
                .fetch_one(&mut *connection)
                .await
                .unwrap();
        assert_eq!(status, "pending");
    })
    .await;
}
