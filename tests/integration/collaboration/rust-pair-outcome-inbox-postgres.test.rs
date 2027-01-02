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
        sqlx::query("SAVEPOINT foreign_redelivery")
            .execute(&mut *tx)
            .await
            .unwrap();
        let error = open_case(&mut tx, &foreign, &foreign_cmd1)
            .await
            .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_CASE_CONFLICT");
        sqlx::query("ROLLBACK TO SAVEPOINT foreign_redelivery")
            .execute(&mut *tx)
            .await
            .unwrap();
        let own: Vec<i64> = vec![
            sqlx::query_scalar(
                "SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id='cmd-1' AND company_id='company'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
            sqlx::query_scalar(
                "SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id='cmd-1' AND company_id='foreign'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
        ];
        assert_eq!(own, vec![1, 0]);
        let kept_own = read_case(&mut tx, &who, "cmd-1").await.unwrap().unwrap();
        assert_eq!(kept_own.company_id, "company");
        assert_eq!(kept_own.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(kept_own.assignee, "user-assignee");
        assert_eq!(kept_own.latest_query_at, 300);
        assert_eq!(kept_own.receipt_outcome, None);
        assert_eq!(read_case(&mut tx, &foreign, "cmd-1").await.unwrap(), None);
        assert_eq!(
            read_case(&mut tx, &foreign, "cmd-3")
                .await
                .unwrap()
                .unwrap(),
            foreign_case
        );
        let foreign_list = list_cases(
            &mut tx,
            &foreign,
            Some(&UserId::new("user-foreign").unwrap()),
        )
        .await
        .unwrap();
        assert_eq!(
            foreign_list
                .iter()
                .map(|c| c.command_id.as_str())
                .collect::<Vec<_>>(),
            vec!["cmd-3"]
        );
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
        let late = open_case(&mut tx, &who, &open("cmd-1", 100, 160))
            .await
            .unwrap();
        assert_eq!(late, receipted);
        assert_eq!(late.company_id, "company");
        assert_eq!(late.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(late.assignee, "user-assignee");
        assert_eq!(late.status, "open");
        assert_eq!(late.receipt_outcome.as_deref(), Some("confirmed"));
        assert_eq!(late.receipt_reason.as_deref(), Some("peer receipt"));
        assert_eq!(late.receipt_at, Some(400));
        assert_eq!(late.latest_query_at, 400);
        let receipted = open_case(&mut tx, &who, &open("cmd-1", 100, 450))
            .await
            .unwrap();
        assert_eq!(receipted.company_id, "company");
        assert_eq!(receipted.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(receipted.assignee, "user-assignee");
        assert_eq!(receipted.status, "open");
        assert_eq!(receipted.receipt_outcome.as_deref(), Some("confirmed"));
        assert_eq!(receipted.receipt_reason.as_deref(), Some("peer receipt"));
        assert_eq!(receipted.receipt_at, Some(400));
        assert_eq!(receipted.latest_query_at, 450);
        let kept = read_case(&mut tx, &who, "cmd-1").await.unwrap().unwrap();
        assert_eq!(kept, receipted);
        let own: Vec<i64> = vec![
            sqlx::query_scalar(
                "SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id='cmd-1' AND company_id='company'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
            sqlx::query_scalar(
                "SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id='cmd-1' AND company_id='foreign'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
        ];
        assert_eq!(own, vec![1, 0]);
        assert_eq!(read_case(&mut tx, &foreign, "cmd-1").await.unwrap(), None);
        let foreign_kept = read_case(&mut tx, &foreign, "cmd-3")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(foreign_kept, foreign_case);
        assert_eq!(foreign_kept.company_id, "foreign");
        assert_eq!(foreign_kept.receipt_outcome, None);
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
        assert_eq!(committed, receipted);
        assert_eq!(committed.company_id, "company");
        assert_eq!(committed.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(committed.assignee, "user-assignee");
        assert_eq!(committed.latest_query_at, 450);
        assert_eq!(committed.status, "open");
        assert_eq!(committed.receipt_outcome.as_deref(), Some("confirmed"));
        assert_eq!(committed.receipt_reason.as_deref(), Some("peer receipt"));
        assert_eq!(committed.receipt_at, Some(400));
        assert_eq!(read_case(&mut tx, &foreign, "cmd-1").await.unwrap(), None);
        let foreign_committed = read_case(&mut tx, &foreign, "cmd-3")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(foreign_committed, foreign_case);
        assert_eq!(foreign_committed.company_id, "foreign");
        assert_eq!(foreign_committed.receipt_outcome, None);
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn pair_outcome_inbox_reconciliation_redelivery_keeps_one_completed_scoped_case() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let who = actor("user-actor", "company", "a-actor", 1000);
        let foreign = actor("user-foreign", "foreign", "a-foreign", 1000);
        let mut c = pool.raw().acquire().await.unwrap();
        let mut tx = c
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        ensure_schema(&mut tx).await.unwrap();
        let opened = open_case(&mut tx, &who, &open("cmd-redeliver", 100, 160))
            .await
            .unwrap();
        assert_eq!(opened.company_id, "company");
        assert_eq!(opened.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(opened.assignee, "user-assignee");
        assert_eq!(opened.status, "open");
        assert_eq!(opened.receipt_outcome, None);
        let redelivered = open_case(&mut tx, &who, &open("cmd-redeliver", 100, 200))
            .await
            .unwrap();
        assert_eq!(redelivered.latest_query_at, 200);
        assert_eq!(redelivered.receipt_outcome, None);
        let completed = record_receipt(
            &mut tx,
            &who,
            "cmd-redeliver",
            "confirmed",
            Some("peer receipt"),
            400,
        )
        .await
        .unwrap();
        assert_eq!(completed.receipt_outcome.as_deref(), Some("confirmed"));
        assert_eq!(completed.receipt_reason.as_deref(), Some("peer receipt"));
        assert_eq!(completed.receipt_at, Some(400));
        assert_eq!(completed.latest_query_at, 400);
        let stale = open_case(&mut tx, &who, &open("cmd-redeliver", 100, 160))
            .await
            .unwrap();
        assert_eq!(stale, completed);
        let receipted = open_case(&mut tx, &who, &open("cmd-redeliver", 100, 500))
            .await
            .unwrap();
        assert_eq!(receipted.company_id, "company");
        assert_eq!(receipted.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(receipted.assignee, "user-assignee");
        assert_eq!(receipted.status, "open");
        assert_eq!(receipted.receipt_outcome.as_deref(), Some("confirmed"));
        assert_eq!(receipted.receipt_reason.as_deref(), Some("peer receipt"));
        assert_eq!(receipted.receipt_at, Some(400));
        assert_eq!(receipted.latest_query_at, 500);
        let mut foreign_open = open("cmd-foreign", 100, 160);
        foreign_open.assignee = UserId::new("user-foreign").unwrap();
        let foreign_case = open_case(&mut tx, &foreign, &foreign_open)
            .await
            .unwrap();
        assert_eq!(foreign_case.company_id, "foreign");
        let mut foreign_touch = foreign_open.clone();
        foreign_touch.queried_at = 700;
        let foreign_again = open_case(&mut tx, &foreign, &foreign_touch)
            .await
            .unwrap();
        assert_eq!(foreign_again.company_id, "foreign");
        assert_eq!(foreign_again.latest_query_at, 700);
        assert_eq!(foreign_again.receipt_outcome, None);
        let mut foreign_redelivery = open("cmd-redeliver", 100, 600);
        foreign_redelivery.assignee = UserId::new("user-foreign").unwrap();
        sqlx::query("SAVEPOINT foreign_redelivery")
            .execute(&mut *tx)
            .await
            .unwrap();
        let error = open_case(&mut tx, &foreign, &foreign_redelivery)
            .await
            .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_CASE_CONFLICT");
        let error = record_receipt(
            &mut tx,
            &foreign,
            "cmd-redeliver",
            "confirmed",
            None,
            600,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_CASE_NOT_FOUND");
        sqlx::query("ROLLBACK TO SAVEPOINT foreign_redelivery")
            .execute(&mut *tx)
            .await
            .unwrap();
        let counts: Vec<i64> = vec![
            sqlx::query_scalar(
                "SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id='cmd-redeliver' AND company_id='company'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
            sqlx::query_scalar(
                "SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id='cmd-redeliver' AND company_id='foreign'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
            sqlx::query_scalar(
                "SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id='cmd-foreign' AND company_id='foreign'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
            sqlx::query_scalar("SELECT count(*) FROM pair_outcome_inbox_cases")
                .fetch_one(&mut *tx)
                .await
                .unwrap(),
        ];
        assert_eq!(counts, vec![1, 0, 1, 2]);
        assert_eq!(
            read_case(&mut tx, &who, "cmd-redeliver")
                .await
                .unwrap()
                .unwrap(),
            receipted
        );
        assert_eq!(
            read_case(&mut tx, &foreign, "cmd-redeliver").await.unwrap(),
            None
        );
        assert_eq!(read_case(&mut tx, &who, "cmd-foreign").await.unwrap(), None);
        assert_eq!(
            read_case(&mut tx, &foreign, "cmd-foreign")
                .await
                .unwrap()
                .unwrap(),
            foreign_again
        );
        let mine = list_cases(
            &mut tx,
            &who,
            Some(&UserId::new("user-assignee").unwrap()),
        )
        .await
        .unwrap();
        assert_eq!(
            mine.iter().map(|c| c.command_id.as_str()).collect::<Vec<_>>(),
            vec!["cmd-redeliver"]
        );
        let theirs = list_cases(&mut tx, &foreign, None).await.unwrap();
        assert_eq!(
            theirs
                .iter()
                .map(|c| c.command_id.as_str())
                .collect::<Vec<_>>(),
            vec!["cmd-foreign"]
        );
        tx.commit().await.unwrap();
        let mut tx = c
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let committed = read_case(&mut tx, &who, "cmd-redeliver")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(committed, receipted);
        assert_eq!(committed.company_id, "company");
        assert_eq!(committed.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(committed.assignee, "user-assignee");
        assert_eq!(committed.status, "open");
        assert_eq!(committed.receipt_outcome.as_deref(), Some("confirmed"));
        assert_eq!(committed.receipt_reason.as_deref(), Some("peer receipt"));
        assert_eq!(committed.receipt_at, Some(400));
        assert_eq!(committed.latest_query_at, 500);
        let foreign_committed = read_case(&mut tx, &foreign, "cmd-foreign")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(foreign_committed, foreign_again);
        assert_eq!(foreign_committed.company_id, "foreign");
        assert_eq!(foreign_committed.receipt_outcome, None);
        let total: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pair_outcome_inbox_cases")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(total, 2);
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn pair_outcome_inbox_duplicate_resolution_stays_scoped_per_company() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let who = actor("user-actor", "company", "a-actor", 1000);
        let foreign = actor("user-foreign", "foreign", "a-foreign", 1000);
        let mut c = pool.raw().acquire().await.unwrap();
        let mut tx = c
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        ensure_schema(&mut tx).await.unwrap();
        let own_opened = open_case(&mut tx, &who, &open("cmd-own", 100, 160))
            .await
            .unwrap();
        let mut foreign_input = open("cmd-foreign", 100, 180);
        foreign_input.assignee = UserId::new("user-foreign").unwrap();
        let foreign_opened = open_case(&mut tx, &foreign, &foreign_input)
            .await
            .unwrap();
        assert_eq!(own_opened.company_id, "company");
        assert_eq!(foreign_opened.company_id, "foreign");
        let resolved = record_receipt(
            &mut tx,
            &who,
            "cmd-own",
            "confirmed",
            Some("peer receipt"),
            400,
        )
        .await
        .unwrap();
        let foreign_resolved = record_receipt(
            &mut tx,
            &foreign,
            "cmd-foreign",
            "denied",
            Some("peer denial"),
            450,
        )
        .await
        .unwrap();
        assert_eq!(resolved.company_id, "company");
        assert_eq!(resolved.receipt_outcome.as_deref(), Some("confirmed"));
        assert_eq!(resolved.receipt_reason.as_deref(), Some("peer receipt"));
        assert_eq!(resolved.receipt_at, Some(400));
        assert_eq!(resolved.latest_query_at, 400);
        assert_eq!(foreign_resolved.company_id, "foreign");
        assert_eq!(
            foreign_resolved.receipt_outcome.as_deref(),
            Some("denied")
        );
        assert_eq!(
            foreign_resolved.receipt_reason.as_deref(),
            Some("peer denial")
        );
        assert_eq!(foreign_resolved.receipt_at, Some(450));
        assert_eq!(foreign_resolved.latest_query_at, 450);
        assert_eq!(
            record_receipt(
                &mut tx,
                &who,
                "cmd-own",
                "confirmed",
                Some("peer receipt"),
                400,
            )
            .await
            .unwrap(),
            resolved
        );
        assert_eq!(
            record_receipt(
                &mut tx,
                &foreign,
                "cmd-foreign",
                "denied",
                Some("peer denial"),
                450,
            )
            .await
            .unwrap(),
            foreign_resolved
        );
        assert_eq!(
            open_case(&mut tx, &who, &open("cmd-own", 100, 160))
                .await
                .unwrap(),
            resolved
        );
        assert_eq!(
            open_case(&mut tx, &foreign, &foreign_input)
                .await
                .unwrap(),
            foreign_resolved
        );
        let resolved = open_case(&mut tx, &who, &open("cmd-own", 100, 500))
            .await
            .unwrap();
        assert_eq!(resolved.company_id, "company");
        assert_eq!(resolved.latest_query_at, 500);
        assert_eq!(resolved.receipt_outcome.as_deref(), Some("confirmed"));
        assert_eq!(resolved.receipt_at, Some(400));
        let mut foreign_touch = foreign_input.clone();
        foreign_touch.queried_at = 550;
        let foreign_resolved = open_case(&mut tx, &foreign, &foreign_touch)
            .await
            .unwrap();
        assert_eq!(foreign_resolved.company_id, "foreign");
        assert_eq!(foreign_resolved.latest_query_at, 550);
        assert_eq!(foreign_resolved.receipt_outcome.as_deref(), Some("denied"));
        assert_eq!(foreign_resolved.receipt_at, Some(450));
        sqlx::query("SAVEPOINT cross_duplicate")
            .execute(&mut *tx)
            .await
            .unwrap();
        let mut foreign_redelivery = open("cmd-own", 100, 600);
        foreign_redelivery.assignee = UserId::new("user-foreign").unwrap();
        let error = open_case(&mut tx, &foreign, &foreign_redelivery)
            .await
            .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_CASE_CONFLICT");
        let error = record_receipt(
            &mut tx,
            &foreign,
            "cmd-own",
            "confirmed",
            Some("peer receipt"),
            400,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_CASE_NOT_FOUND");
        let error = open_case(&mut tx, &who, &open("cmd-foreign", 100, 600))
            .await
            .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_CASE_CONFLICT");
        let error = record_receipt(
            &mut tx,
            &who,
            "cmd-foreign",
            "denied",
            Some("peer denial"),
            450,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_CASE_NOT_FOUND");
        sqlx::query("ROLLBACK TO SAVEPOINT cross_duplicate")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("SAVEPOINT conflicting_resolution")
            .execute(&mut *tx)
            .await
            .unwrap();
        let error = record_receipt(&mut tx, &who, "cmd-own", "denied", None, 500)
            .await
            .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_RECEIPT_CONFLICT");
        let error = record_receipt(
            &mut tx,
            &foreign,
            "cmd-foreign",
            "confirmed",
            None,
            500,
        )
        .await
        .unwrap_err();
        assert_eq!(code(error), "PAIR_OUTCOME_RECEIPT_CONFLICT");
        sqlx::query("ROLLBACK TO SAVEPOINT conflicting_resolution")
            .execute(&mut *tx)
            .await
            .unwrap();
        let counts: Vec<i64> = vec![
            sqlx::query_scalar(
                "SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id='cmd-own' AND company_id='company'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
            sqlx::query_scalar(
                "SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id='cmd-own' AND company_id='foreign'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
            sqlx::query_scalar(
                "SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id='cmd-foreign' AND company_id='foreign'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
            sqlx::query_scalar(
                "SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id='cmd-foreign' AND company_id='company'",
            )
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
            sqlx::query_scalar("SELECT count(*) FROM pair_outcome_inbox_cases")
                .fetch_one(&mut *tx)
                .await
                .unwrap(),
        ];
        assert_eq!(counts, vec![1, 0, 1, 0, 2]);
        assert_eq!(
            read_case(&mut tx, &who, "cmd-own").await.unwrap().unwrap(),
            resolved
        );
        assert_eq!(
            read_case(&mut tx, &foreign, "cmd-foreign")
                .await
                .unwrap()
                .unwrap(),
            foreign_resolved
        );
        assert_eq!(read_case(&mut tx, &foreign, "cmd-own").await.unwrap(), None);
        assert_eq!(read_case(&mut tx, &who, "cmd-foreign").await.unwrap(), None);
        let own = list_cases(&mut tx, &who, None).await.unwrap();
        assert_eq!(
            own.iter().map(|c| c.command_id.as_str()).collect::<Vec<_>>(),
            vec!["cmd-own"]
        );
        let theirs = list_cases(&mut tx, &foreign, None).await.unwrap();
        assert_eq!(
            theirs
                .iter()
                .map(|c| c.command_id.as_str())
                .collect::<Vec<_>>(),
            vec!["cmd-foreign"]
        );
        tx.commit().await.unwrap();
        let mut tx = c
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        assert_eq!(
            read_case(&mut tx, &who, "cmd-own").await.unwrap().unwrap(),
            resolved
        );
        assert_eq!(
            read_case(&mut tx, &foreign, "cmd-foreign")
                .await
                .unwrap()
                .unwrap(),
            foreign_resolved
        );
        assert_eq!(read_case(&mut tx, &foreign, "cmd-own").await.unwrap(), None);
        assert_eq!(read_case(&mut tx, &who, "cmd-foreign").await.unwrap(), None);
        let total: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pair_outcome_inbox_cases")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(total, 2);
        tx.rollback().await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn pair_outcome_inbox_unresolved_case_redelivery_after_restart_stays_deduplicated() {
    fixture::with_database(3, |pool| async move {
        setup(&pool).await;
        let who = actor("user-actor", "company", "a-actor", 1000);
        let opened = {
            let mut c = pool.raw().acquire().await.unwrap();
            let mut tx = c
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            ensure_schema(&mut tx).await.unwrap();
            let opened = open_case(&mut tx, &who, &open("cmd-restart", 100, 260))
                .await
                .unwrap();
            tx.commit().await.unwrap();
            opened
        };
        assert_eq!(opened.command_id, "cmd-restart");
        assert_eq!(opened.company_id, "company");
        assert_eq!(opened.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(opened.assignee, "user-assignee");
        assert_eq!(opened.status, "open");
        assert_eq!(opened.receipt_outcome, None);
        assert_eq!(opened.receipt_reason, None);
        assert_eq!(opened.receipt_at, None);
        assert_eq!(opened.latest_query_at, 260);
        let mut restarted = pool.raw().acquire().await.unwrap();
        let mut tx = restarted
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        let stale = open_case(&mut tx, &who, &open("cmd-restart", 100, 160))
            .await
            .unwrap();
        assert_eq!(stale, opened);
        let replayed = open_case(&mut tx, &who, &open("cmd-restart", 100, 300))
            .await
            .unwrap();
        assert_eq!(replayed.company_id, "company");
        assert_eq!(replayed.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(replayed.payload, opened.payload);
        assert_eq!(replayed.assignee, "user-assignee");
        assert_eq!(replayed.status, "open");
        assert_eq!(replayed.receipt_outcome, None);
        assert_eq!(replayed.receipt_reason, None);
        assert_eq!(replayed.receipt_at, None);
        assert_eq!(replayed.latest_query_at, 300);
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id='cmd-restart'")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(count, 1);
        assert_eq!(
            read_case(&mut tx, &who, "cmd-restart").await.unwrap().unwrap(),
            replayed
        );
        tx.commit().await.unwrap();
        let mut tx = restarted
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .unwrap();
        assert_eq!(
            read_case(&mut tx, &who, "cmd-restart").await.unwrap().unwrap(),
            replayed
        );
        let total: i64 =
            sqlx::query_scalar("SELECT count(*) FROM pair_outcome_inbox_cases")
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(total, 1);
        tx.rollback().await.unwrap();
    })
    .await;
}
