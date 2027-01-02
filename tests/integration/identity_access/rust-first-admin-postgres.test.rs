#[path = "../../support/rust-postgres.rs"]
mod database;
#[path = "../../support/rust-account.rs"]
mod fixture;
use erpx_identity_access_server::public::*;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, load_migrations, migrate_database,
};
use sqlx::Row;
use std::sync::Arc;

async fn setup(pool: &DatabasePool) -> (Arc<FirstAdmin>, Arc<AccountAuthentication>) {
    let files = load_migrations(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres"),
        MigrationTrack::Control,
    )
    .await
    .unwrap();
    migrate_database(pool, MigrationTrack::Control, &files)
        .await
        .unwrap();
    for h in fixture::holding_registry().configured() {
        sqlx::query("INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding)VALUES($1,$2,$2,$3,$4,$5)").bind(h.holding_id.as_str()).bind(&h.slug).bind(&h.write_binding).bind(&h.read_binding).bind(&h.files_binding).execute(pool.raw()).await.unwrap();
    }
    let passwords = Arc::new(Argon2Passwords::new(2).unwrap());
    let first_admin = Arc::new(FirstAdmin::new(
        Arc::new(
            PostgresFirstAdmin::from_control_database(
                pool.clone(),
                "development".into(),
                Arc::new(fixture::FixedClock),
            )
            .unwrap(),
        ),
        passwords.clone(),
        Arc::new(SystemAuthenticationSecrets),
        Arc::new(fixture::FixedClock),
    ));
    let authentication = Arc::new(
        AccountAuthentication::new(
            fixture::policy(),
            Arc::new(
                PostgresAccountRepository::from_control_database(
                    pool.clone(),
                    "development".into(),
                    true,
                    Arc::new(fixture::RecordedFixtureRevocations::default()),
                    Arc::new(fixture::FixedClock),
                    fixture::holding_registry(),
                )
                .unwrap(),
            ),
            passwords,
            Arc::new(SystemAuthenticationSecrets),
            Arc::new(fixture::FixedClock),
        )
        .unwrap(),
    );
    (first_admin, authentication)
}

#[tokio::test]
async fn fresh_database_creates_verified_platform_admin_who_can_sign_in() {
    database::with_database(2, |pool| async move {
        let (first_admin, authentication) = setup(&pool).await;
        let created = first_admin
            .create(
                "First Admin".into(),
                "first-admin@example.test",
                "synthetic-first-admin-password".into(),
            )
            .await
            .unwrap();
        assert!(created.user_id.starts_with("usr_first_admin_"));
        assert_eq!(created.created_at, fixture::NOW);
        let verified: i64 =
            sqlx::query_scalar("SELECT \"emailVerified\" FROM \"user\" WHERE id=$1")
                .bind(&created.user_id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(verified, 1);
        let stored: String = sqlx::query_scalar("SELECT password FROM account WHERE \"userId\"=$1")
            .bind(&created.user_id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert!(stored.starts_with("$argon2id$v=19$"));
        let principal: String =
            sqlx::query_scalar("SELECT status FROM principals WHERE user_id=$1")
                .bind(&created.user_id)
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(principal, "active");
        let row = sqlx::query(
            "SELECT role,modules_json,valid_from,valid_until FROM platform_assignments WHERE id=$1",
        )
        .bind(&created.assignment_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(row.get::<String, _>("role"), "platform_admin");
        let modules: Vec<String> =
            serde_json::from_str(&row.get::<String, _>("modules_json")).unwrap();
        assert_eq!(modules.len(), 33);
        assert!(modules.contains(&"identity_access".to_string()));
        assert_eq!(
            row.get::<i64, _>("valid_until") - row.get::<i64, _>("valid_from"),
            365 * 86_400_000
        );
        let active: bool = sqlx::query_scalar("SELECT iam_assignment_active($1,$2)")
            .bind(&created.assignment_id)
            .bind(fixture::NOW)
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert!(active);
        let members: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM iam_members WHERE company_id='platform' AND user_id=$1 AND principal_id=$2 AND status='active' AND login_policy='local'",
        )
        .bind(&created.user_id)
        .bind(&created.principal_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(members, 1);
        let readable: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM platform_assignments a LEFT JOIN iam_members m ON m.company_id='platform' AND m.user_id=a.user_id WHERE a.id=$1 AND a.user_id=$2 AND COALESCE(m.status,'active')='active')",
        )
        .bind(&created.assignment_id)
        .bind(&created.user_id)
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert!(readable);
        let signed = authentication
            .sign_in(
                "first-admin@example.test",
                "synthetic-first-admin-password".into(),
                &fixture::empty(),
                None,
            )
            .await
            .unwrap();
        assert_eq!(signed.result.session.user.id, created.user_id);
        assert!(signed.result.session.user.email_verified);
    })
    .await;
}

#[tokio::test]
async fn second_first_admin_is_refused_without_duplicate_rows() {
    database::with_database(2, |pool| async move {
        let (first_admin, _authentication) = setup(&pool).await;
        first_admin
            .create(
                "First Admin".into(),
                "first-admin@example.test",
                "synthetic-first-admin-password".into(),
            )
            .await
            .unwrap();
        let second = first_admin
            .create(
                "Second Admin".into(),
                "second-admin@example.test",
                "synthetic-second-admin-password".into(),
            )
            .await;
        fixture::assert_error(second, "FIRST_ADMIN_EXISTS");
        let users: i64 = sqlx::query_scalar("SELECT count(*) FROM \"user\"")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(users, 1);
        let second_email: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM \"user\" WHERE lower(email)='second-admin@example.test'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(second_email, 0);
        let assignments: i64 = sqlx::query_scalar("SELECT count(*) FROM platform_assignments")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(assignments, 1);
        let members: i64 = sqlx::query_scalar("SELECT count(*) FROM iam_members")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(members, 1);
    })
    .await;
}

#[tokio::test]
async fn pre_existing_platform_admin_refuses_first_admin_for_another_email() {
    database::with_database(2, |pool| async move {
        let (first_admin, _authentication) = setup(&pool).await;
        sqlx::query("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES('seeded-admin','Seeded Admin','seeded-admin@example.test',1,$1,$1)")
            .bind(fixture::NOW)
            .execute(pool.raw())
            .await
            .unwrap();
        sqlx::query("INSERT INTO platform_assignments(id,user_id,role,modules_json,valid_from,valid_until,version) VALUES('bootstrap-admin-seeded-admin','seeded-admin','platform_admin','[]',$1,$2,1)")
            .bind(fixture::NOW - 1000)
            .bind(fixture::NOW + 1000)
            .execute(pool.raw())
            .await
            .unwrap();
        let refused = first_admin
            .create(
                "First Admin".into(),
                "first-admin@example.test",
                "synthetic-first-admin-password".into(),
            )
            .await;
        fixture::assert_error(refused, "FIRST_ADMIN_EXISTS");
        let attempted: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM \"user\" WHERE lower(email)='first-admin@example.test'",
        )
        .fetch_one(pool.raw())
        .await
        .unwrap();
        assert_eq!(attempted, 0);
        let assignments: i64 =
            sqlx::query_scalar("SELECT count(*) FROM platform_assignments")
                .fetch_one(pool.raw())
                .await
                .unwrap();
        assert_eq!(assignments, 1);
    })
    .await;
}
