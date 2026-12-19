#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"] mod fixture;
use erpx_collaboration_server::public::pair_outcome_inbox::{
    Actor, Error, OpenCase, ensure_schema, list_cases, open_case, read_case, record_receipt,
};
use erpx_platform_runtime_server::public::postgres::{
    MigrationTrack, PgTransactionError, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};
use sqlx::Connection;

fn code(error: Error) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(error) => panic!("{error:?}"),
    }
}

fn actor(user: &str, company: &str, assignment: &str, now: i64) -> Actor {
    Actor {
        user: UserId::new(user).unwrap(),
        company: CompanyId::new(company).unwrap(),
        assignment: AssignmentId::new(assignment).unwrap(),
        now,
    }
}

fn open(command_id: &str, sent_at: i64, queried_at: i64) -> OpenCase {
    OpenCase {
        command_id: command_id.into(),
        pair_id: "pair-1".into(),
        branch_id: Some("branch-1".into()),
        package_id: "pos".into(),
        kind: "charge_to_room".into(),
        payload: "{\"amount\":1500,\"room\":\"101\"}".into(),
        sent_at,
        queried_at,
        assignee: UserId::new("user-assignee").unwrap(),
    }
}

async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','reviewer','Reviewer',true,1,'active'),\
         ('foreign','foreign_reviewer','Foreign reviewer',true,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','reviewer',1,'[]','[]','[\"holding\",\"branch\"]','system',0),\
         ('foreign','foreign_reviewer',1,'[]','[]','[\"holding\"]','system',0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
         ('a-actor','user-actor','reviewer','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('a-assignee','user-assignee','reviewer','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('a-expired','user-expired','reviewer','[]','company',NULL,0,1,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('a-foreign','user-foreign','foreign_reviewer','[]','foreign',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn pair_outcome_inbox_opens_one_case_per_command_and_receipt_updates_it() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let who = actor("user-actor", "company", "a-actor", 1000);
        let foreign = actor("user-foreign", "foreign", "a-foreign", 1000);
        let expired = actor("user-expired", "company", "a-expired", 1000);
        let mut c = pool.raw().acquire().await.unwrap();
        let mut tx = c
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        ensure_schema(&mut tx).await.unwrap();
        let first = open_case(&mut tx, &who, &open("cmd-1", 100, 160))
            .await
            .unwrap();
        assert_eq!(first.command_id, "cmd-1");
        assert_eq!(first.company_id, "company");
        assert_eq!(first.pair_id, "pair-1");
        assert_eq!(first.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(first.package_id, "pos");
        assert_eq!(first.kind, "charge_to_room");
        assert_eq!(first.payload, "{\"amount\":1500,\"room\":\"101\"}");
        assert_eq!(first.sent_at, 100);
        assert_eq!(first.latest_query_at, 160);
        assert_eq!(first.assignee, "user-assignee");
        assert_eq!(first.status, "open");
        assert_eq!(first.receipt_outcome, None);
        let read = read_case(&mut tx, &who, "cmd-1").await.unwrap().unwrap();
        assert_eq!(read, first);
        let again = open_case(&mut tx, &who, &open("cmd-1", 100, 300))
            .await
            .unwrap();
        assert_eq!(again.latest_query_at, 300);
        assert_eq!(again.status, "open");
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pair_outcome_inbox_cases WHERE company_id='company'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(count, 1);
        sqlx::query("SAVEPOINT different_payload")
            .execute(&mut *tx)
            .await
            .unwrap();
        let mut drift = open("cmd-1", 100, 320);
        drift.payload = "{\"amount\":1400,\"room\":\"101\"}".into();
        let error = open_case(&mut tx, &who, &drift).await.unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_CASE_CONFLICT");
        sqlx::query("ROLLBACK TO SAVEPOINT different_payload")
            .execute(&mut *tx)
            .await
            .unwrap();
        let kept = read_case(&mut tx, &who, "cmd-1").await.unwrap().unwrap();
        assert_eq!(kept.payload, "{\"amount\":1500,\"room\":\"101\"}");
        assert_eq!(kept.latest_query_at, 300);
        let second = open_case(&mut tx, &who, &open("cmd-2", 200, 260))
            .await
            .unwrap();
        assert_eq!(second.command_id, "cmd-2");
        assert_eq!(second.latest_query_at, 260);
        let listed = list_cases(&mut tx, &who, None).await.unwrap();
        assert_eq!(
            listed.iter().map(|c| c.command_id.as_str()).collect::<Vec<_>>(),
            vec!["cmd-1", "cmd-2"]
        );
        let mine = list_cases(
            &mut tx,
            &who,
            Some(&UserId::new("user-assignee").unwrap()),
        )
        .await
        .unwrap();
        assert_eq!(mine.len(), 2);
        let none: Vec<_> = list_cases(
            &mut tx,
            &who,
            Some(&UserId::new("user-actor").unwrap()),
        )
        .await
        .unwrap();
        assert!(none.is_empty());
        let error = open_case(&mut tx, &expired, &open("cmd-9", 100, 160))
            .await
            .unwrap_err();
        assert_eq!(code(error), "MEMBERSHIP_REQUIRED");
        let mut inactive_assignee = open("cmd-9", 100, 160);
        inactive_assignee.assignee = UserId::new("user-expired").unwrap();
        let error = open_case(&mut tx, &who, &inactive_assignee)
            .await
            .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_ASSIGNEE_INACTIVE");
        let mut foreign_open = open("cmd-3", 100, 160);
        foreign_open.assignee = UserId::new("user-foreign").unwrap();
        let foreign_case = open_case(&mut tx, &foreign, &foreign_open)
            .await
            .unwrap();
        assert_eq!(foreign_case.company_id, "foreign");
        assert_eq!(read_case(&mut tx, &who, "cmd-3").await.unwrap(), None);
        let mut foreign_cmd1 = open("cmd-1", 100, 160);
        foreign_cmd1.assignee = UserId::new("user-foreign").unwrap();
        let error = open_case(&mut tx, &foreign, &foreign_cmd1)
            .await
            .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_CASE_CONFLICT");
        let receipted = record_receipt(
            &mut tx,
            &who,
            "cmd-1",
            "confirmed",
            Some("peer receipt"),
            400,
        )
        .await
        .unwrap();
        assert_eq!(receipted.receipt_outcome.as_deref(), Some("confirmed"));
        assert_eq!(receipted.receipt_reason.as_deref(), Some("peer receipt"));
        assert_eq!(receipted.receipt_at, Some(400));
        assert_eq!(receipted.latest_query_at, 400);
        assert_eq!(receipted.status, "open");
        let repeated = record_receipt(
            &mut tx,
            &who,
            "cmd-1",
            "confirmed",
            Some("peer receipt"),
            400,
        )
        .await
        .unwrap();
        assert_eq!(repeated, receipted);
        sqlx::query("SAVEPOINT different_receipt")
            .execute(&mut *tx)
            .await
            .unwrap();
        let error = record_receipt(&mut tx, &who, "cmd-1", "denied", None, 500)
            .await
            .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_RECEIPT_CONFLICT");
        sqlx::query("ROLLBACK TO SAVEPOINT different_receipt")
            .execute(&mut *tx)
            .await
            .unwrap();
        let error = record_receipt(&mut tx, &who, "cmd-404", "confirmed", None, 400)
            .await
            .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_CASE_NOT_FOUND");
        let error = record_receipt(&mut tx, &who, "cmd-2", "confirmed", None, 150)
            .await
            .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_CASE_INVALID");
        let read = read_case(&mut tx, &who, "cmd-1").await.unwrap().unwrap();
        assert_eq!(read, receipted);
        let listed = list_cases(&mut tx, &who, None).await.unwrap();
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().all(|c| c.status == "open"));
        tx.commit().await.unwrap();
        let mut tx = c
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let total: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pair_outcome_inbox_cases")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(total, 3);
        let committed = read_case(&mut tx, &who, "cmd-1").await.unwrap().unwrap();
        assert_eq!(committed.latest_query_at, 400);
        assert_eq!(committed.status, "open");
        tx.rollback().await.unwrap();
    })
    .await;
}
