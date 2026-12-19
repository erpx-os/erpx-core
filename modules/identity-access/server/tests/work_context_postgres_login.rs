#[path = "../../../../tests/support/rust-postgres.rs"]
mod fixture;
use erpx_identity_access_server::public::work_context::*;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, HoldingId, RecordId, TimestampMillis, UserId,
};
struct FixedClock(i64);
impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}
fn request(now: i64) -> WorkContextRequest {
    WorkContextRequest {
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        branch_slug: Some("north".into()),
        department_slug: Some("engineering".into()),
        session_id: RecordId::new("session").unwrap(),
        user_id: UserId::new("user").unwrap(),
        session_expires_at: now + 3600000,
        expected: Some(ExpectedWorkSelection {
            revision: 7,
            assignment_id: AssignmentId::new("grant").unwrap(),
            assignment_version: 3,
        }),
        mutation: true,
    }
}
async fn seed(
    pool: &DatabasePool,
    now: i64,
    scope_kind: &str,
    scope_node_id: Option<&str>,
    valid_from: i64,
    valid_until: i64,
    selection_expires_at: i64,
) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company','company','acme','Acme',NULL,'company',NULL,'active'),('branch','branch','north','North','company','company','branch','active'),('department','department','engineering','Engineering','branch','company','branch','active'); INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_rust_context','Finance preparer',true,1,'active'); INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_rust_context',1,'[\"finance.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0),('*','custom_rust_context',2,'[\"finance.read\"]','[]','[\"department\"]','fixture',0);").execute(pool.raw()).await.unwrap();
    sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,version,scope_kind,scope_node_id) VALUES('grant','user','custom_rust_context','[\"finance\"]','company','branch',$1,$2,3,$3,$4)")
        .bind(valid_from)
        .bind(valid_until)
        .bind(scope_kind)
        .bind(scope_node_id)
        .execute(pool.raw())
        .await
        .unwrap();
    sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES('session','user','company','grant',3,7,$1,$2)")
        .bind(selection_expires_at)
        .bind(now)
        .execute(pool.raw())
        .await
        .unwrap();
}
async fn inspect(
    pool: &DatabasePool,
    now: i64,
    req: &WorkContextRequest,
) -> Result<CurrentWorkSelection, PgTransactionError<BusinessError>> {
    let uow = PgUnitOfWork::new(pool.clone());
    let req = req.clone();
    uow.run::<_, BusinessError, _>(TransactionOptions::default(), move |conn| {
        let req = req.clone();
        Box::pin(async move {
            let mut port = PgWorkContextReader::new(HoldingId::new("h001").unwrap(), conn);
            inspect_current_work_selection(&mut port, &FixedClock(now), &req).await
        })
    })
    .await
}
fn code(result: &Result<CurrentWorkSelection, PgTransactionError<BusinessError>>) -> &str {
    match result {
        Err(PgTransactionError::Business(error)) => &error.code,
        other => panic!("expected business denial, got {other:?}"),
    }
}
async fn now(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar("SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}
#[tokio::test]
async fn holding_scoped_assignment_passes_branched_and_company_only_and_denies_foreign_company() {
    fixture::with_database(2, |pool| async move {
        let now = now(&pool).await;
        seed(
            &pool,
            now,
            "holding",
            None,
            now - 1000,
            now + 3600000,
            now + 3600000,
        )
        .await;
        let branched = inspect(&pool, now, &request(now)).await.unwrap();
        assert_eq!(branched.assignment().scope_kind, WorkScopeKind::Holding);
        assert_eq!(branched.workspace().branch_slug.as_deref(), Some("north"));
        assert_eq!(branched.role_revision(), 1);
        let mut company_request = request(now);
        company_request.branch_slug = None;
        company_request.department_slug = None;
        let company = inspect(&pool, now, &company_request).await.unwrap();
        assert!(company.workspace().branch_id.is_none());
        assert!(company.workspace().department_id.is_none());
        sqlx::query("UPDATE assignments SET company_id='foreign' WHERE id='grant'")
            .execute(pool.raw())
            .await
            .unwrap();
        let foreign = inspect(&pool, now, &request(now)).await;
        assert_eq!(code(&foreign), "WORK_ROLE_UNAVAILABLE");
    })
    .await;
}
#[tokio::test]
async fn branch_scoped_assignment_passes_its_branch_and_denies_foreign_branch_company_only_and_foreign_company() {
    fixture::with_database(2, |pool| async move {
        let now = now(&pool).await;
        seed(
            &pool,
            now,
            "branch",
            Some("branch"),
            now - 1000,
            now + 3600000,
            now + 3600000,
        )
        .await;
        sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('other-branch','branch','south','South','company','company','other-branch','active');").execute(pool.raw()).await.unwrap();
        let branched = inspect(&pool, now, &request(now)).await.unwrap();
        assert_eq!(branched.assignment().scope_kind, WorkScopeKind::Branch);
        assert_eq!(
            branched.assignment().scope_node_id.as_ref().map(|id| id.as_str()),
            Some("branch")
        );
        assert_eq!(branched.workspace().branch_slug.as_deref(), Some("north"));
        assert_eq!(branched.role_revision(), 1);
        let mut south_request = request(now);
        south_request.branch_slug = Some("south".into());
        south_request.department_slug = None;
        let south = inspect(&pool, now, &south_request).await;
        assert_eq!(code(&south), "WORK_ROLE_UNAVAILABLE");
        let mut company_request = request(now);
        company_request.branch_slug = None;
        company_request.department_slug = None;
        let company = inspect(&pool, now, &company_request).await;
        assert_eq!(code(&company), "WORK_ROLE_UNAVAILABLE");
        sqlx::query("UPDATE assignments SET scope_node_id=NULL WHERE id='grant'")
            .execute(pool.raw())
            .await
            .unwrap();
        let no_node = inspect(&pool, now, &request(now)).await;
        assert_eq!(code(&no_node), "WORK_ROLE_UNAVAILABLE");
        sqlx::query(
            "UPDATE assignments SET scope_node_id='branch',company_id='foreign' WHERE id='grant'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let foreign = inspect(&pool, now, &request(now)).await;
        assert_eq!(code(&foreign), "WORK_ROLE_UNAVAILABLE");
    })
    .await;
}
#[tokio::test]
async fn expired_selection_or_assignment_never_passes_login_time_checks() {
    fixture::with_database(2, |pool| async move {
        let now = now(&pool).await;
        seed(
            &pool,
            now,
            "branch",
            Some("branch"),
            now - 1000,
            now + 3600000,
            now + 3600000,
        )
        .await;
        for expires_at in [now, now - 1] {
            sqlx::query("UPDATE active_work_contexts SET expires_at=$1 WHERE session_id='session'")
                .bind(expires_at)
                .execute(pool.raw())
                .await
                .unwrap();
            let result = inspect(&pool, now, &request(now)).await;
            assert_eq!(code(&result), "WORK_ROLE_UNAVAILABLE");
        }
        sqlx::query("UPDATE active_work_contexts SET expires_at=$1 WHERE session_id='session'")
            .bind(now + 3600000)
            .execute(pool.raw())
            .await
            .unwrap();
        for valid_until in [now, now - 1] {
            sqlx::query("UPDATE assignments SET valid_until=$1 WHERE id='grant'")
                .bind(valid_until)
                .execute(pool.raw())
                .await
                .unwrap();
            let result = inspect(&pool, now, &request(now)).await;
            assert_eq!(code(&result), "WORK_ROLE_UNAVAILABLE");
        }
        sqlx::query("UPDATE assignments SET valid_from=$1,valid_until=$2 WHERE id='grant'")
            .bind(now + 1000)
            .bind(now + 3600000)
            .execute(pool.raw())
            .await
            .unwrap();
        let not_yet_valid = inspect(&pool, now, &request(now)).await;
        assert_eq!(code(&not_yet_valid), "WORK_ROLE_UNAVAILABLE");
        sqlx::query("UPDATE assignments SET valid_from=$1 WHERE id='grant'")
            .bind(now)
            .execute(pool.raw())
            .await
            .unwrap();
        let valid_from_now = inspect(&pool, now, &request(now)).await.unwrap();
        assert_eq!(valid_from_now.assignment().id.as_str(), "grant");
    })
    .await;
}
