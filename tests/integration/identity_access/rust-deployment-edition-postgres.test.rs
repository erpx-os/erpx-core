#[path = "../../support/rust-effective-authority.rs"]
mod auth;
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use auth::*;
use erpx_identity_access_server::public::effective_authority::{
    HoldingWorkAuthorizer, PgQueuedWorkAuthorizer, PgQueuedWorkSourcePort, QueuedWorkBinding,
    WorkAuthorizationRequest, require_effective_authority_sources_held,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use sqlx::{AssertSqlSafe, PgConnection, Row};

fn code<T: std::fmt::Debug>(result: Result<T, PgTransactionError<BusinessError>>, expected: &str) {
    assert!(
        matches!(result, Err(PgTransactionError::Business(ref e)) if e.code == expected),
        "expected {expected}, got {result:?}"
    );
}

#[derive(Clone)]
struct FixtureQueuedSource;
struct FixtureOwnedSource {
    binding: QueuedWorkBinding,
    payload: String,
    deadline: i64,
    transaction: (String, i32, String),
}
fn source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "QUEUED_OWNER_SOURCE_CHANGED",
        "The original owner source changed.",
    )
}
async fn transaction(
    connection: &mut PgConnection,
) -> Result<(String, i32, String), PgTransactionError<BusinessError>> {
    Ok(sqlx::query_as(
        "SELECT current_database()::text,pg_backend_pid(),pg_current_xact_id()::text",
    )
    .fetch_one(connection)
    .await?)
}
impl PgQueuedWorkSourcePort for FixtureQueuedSource {
    type Source = FixtureOwnedSource;
    fn load_source<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        now: i64,
    ) -> PgWorkFuture<'c, Self::Source, BusinessError> {
        Box::pin(async move {
            let row = sqlx::query("SELECT company_id,user_id,payload,deadline FROM native_queued_owner_jobs WHERE id='job' AND token='lease' AND deadline>$1 FOR UPDATE").bind(now).fetch_optional(&mut *connection).await?.ok_or_else(source_changed)?;
            let payload: String = row.try_get("payload")?;
            let binding = QueuedWorkBinding::parse(&payload)?;
            if binding.company_id.as_str() != row.try_get::<String, _>("company_id")?
                || binding.user_id.as_str() != row.try_get::<String, _>("user_id")?
            {
                return Err(source_changed().into());
            }
            Ok(FixtureOwnedSource {
                binding,
                payload,
                deadline: row.try_get("deadline")?,
                transaction: transaction(connection).await?,
            })
        })
    }
    fn binding(&self, source: &Self::Source) -> Result<QueuedWorkBinding, BusinessError> {
        Ok(source.binding.clone())
    }
    fn require_current<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        source: &'c Self::Source,
        now: i64,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            if source.deadline <= now || source.transaction != transaction(&mut *connection).await?
            {
                return Err(source_changed().into());
            }
            let payload = sqlx::query_scalar::<_, String>("SELECT payload FROM native_queued_owner_jobs WHERE id='job' AND token='lease' AND deadline>$1").bind(now).fetch_optional(connection).await?;
            if payload.as_deref() != Some(source.payload.as_str()) {
                return Err(source_changed().into());
            }
            Ok(())
        })
    }
}
async fn queue_from_current(authorizer: &HoldingWorkAuthorizer) {
    authorizer
        .execute("acme.example.test", proof(), input(), access(), |connection, current| {
            Box::pin(async move {
                sqlx::query("CREATE TABLE native_queued_owner_jobs(id text PRIMARY KEY,company_id text,user_id text,payload text,token text,deadline bigint)").execute(&mut *connection).await?;
                let snapshot = QueuedWorkBinding::from_current(current).to_json()?;
                sqlx::query("INSERT INTO native_queued_owner_jobs VALUES('job','company','user',$1,'lease',$2)").bind(snapshot).bind(NOW + 10000).execute(connection).await?;
                Ok(())
            })
        })
        .await
        .unwrap();
}
async fn admit(
    authorizer: &HoldingWorkAuthorizer,
) -> Result<(), PgTransactionError<BusinessError>> {
    authorizer
        .execute("acme.example.test", proof(), input(), access(), |connection, current| {
            Box::pin(async move {
                assert!(current.has_permission("finance.write"));
                assert!(!current.has_permission("finance.pay"));
                require_effective_authority_sources_held(connection)
                    .await
                    .map_err(|error| match error {
                        PgTransactionError::Business(error) => error,
                        _ => BusinessError::new(
                            FailureKind::Unavailable,
                            "IAM_AUTHORITY_UNAVAILABLE",
                            "Unable to read current authority.",
                        ),
                    })?;
                Ok(())
            })
        })
        .await
}
async fn queued_admit(
    queued: &PgQueuedWorkAuthorizer,
) -> Result<(), PgTransactionError<BusinessError>> {
    queued
        .execute(FixtureQueuedSource, access(), |_, current, _| {
            Box::pin(async move {
                current.require_permission("finance.write")?;
                Ok(())
            })
        })
        .await
}
const ENTERPRISE_PERMISSION: &str = "automation.cross_company.manage";
fn enterprise_access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: ENTERPRISE_PERMISSION.into(),
        module: None,
        destination: "identity-access/automation".into(),
        api: true,
    }
}
async fn assert_enterprise_grant(holding: &DatabasePool) {
    let granted: String = sqlx::query_scalar("SELECT permissions_json::text FROM iam_role_revisions WHERE company_id='*' AND role_id='custom_native_authority' AND revision=1").fetch_one(holding.raw()).await.unwrap();
    assert!(granted.contains(ENTERPRISE_PERMISSION));
    assert!(granted.contains("finance.read"));
    assert!(granted.contains("finance.write"));
    assert!(granted.contains("module.finance.read"));
}
async fn enterprise_admit(
    authorizer: &HoldingWorkAuthorizer,
) -> Result<(), PgTransactionError<BusinessError>> {
    authorizer
        .execute(
            "acme.example.test",
            proof(),
            input(),
            enterprise_access(),
            |connection, current| {
                Box::pin(async move {
                    assert!(current.has_permission(ENTERPRISE_PERMISSION));
                    assert!(current.has_permission("finance.write"));
                    assert!(!current.has_permission("finance.pay"));
                    require_effective_authority_sources_held(connection)
                        .await
                        .map_err(|error| match error {
                            PgTransactionError::Business(error) => error,
                            _ => BusinessError::new(
                                FailureKind::Unavailable,
                                "IAM_AUTHORITY_UNAVAILABLE",
                                "Unable to read current authority.",
                            ),
                        })?;
                    Ok(())
                })
            },
        )
        .await
}
async fn queued_enterprise_admit(
    queued: &PgQueuedWorkAuthorizer,
) -> Result<(), PgTransactionError<BusinessError>> {
    queued
        .execute(FixtureQueuedSource, enterprise_access(), |_, current, _| {
            Box::pin(async move {
                current.require_permission(ENTERPRISE_PERMISSION)?;
                current.require_permission("finance.write")?;
                Ok(())
            })
        })
        .await
}
async fn stored(holding: &DatabasePool) -> Option<String> {
    sqlx::query_scalar::<_, String>(
        "SELECT edition FROM deployment_editions WHERE company_id='company'",
    )
    .fetch_optional(holding.raw())
    .await
    .unwrap()
}
async fn plant(holding: &DatabasePool, edition: &str, version: i64) {
    sqlx::query("INSERT INTO deployment_editions(company_id,edition,version,created_at,updated_at) VALUES('company',$1,$2,$3,$3) ON CONFLICT(company_id) DO UPDATE SET edition=EXCLUDED.edition,version=EXCLUDED.version,updated_at=EXCLUDED.updated_at")
        .bind(edition)
        .bind(version)
        .bind(NOW)
        .execute(holding.raw())
        .await
        .unwrap();
}
async fn drop_edition_check(holding: &DatabasePool) -> String {
    let constraint: String = sqlx::query_scalar(
        "SELECT conname FROM pg_constraint WHERE conrelid='deployment_editions'::regclass AND contype='c'",
    )
    .fetch_one(holding.raw())
    .await
    .unwrap();
    sqlx::raw_sql(AssertSqlSafe(format!(
        "ALTER TABLE deployment_editions DROP CONSTRAINT \"{constraint}\""
    )))
    .execute(holding.raw())
    .await
    .unwrap();
    constraint
}
async fn restore_edition_check(holding: &DatabasePool, constraint: &str) {
    sqlx::raw_sql(AssertSqlSafe(format!(
        "ALTER TABLE deployment_editions ADD CONSTRAINT \"{constraint}\" CHECK(edition IN ('community','enterprise'))"
    )))
    .execute(holding.raw())
    .await
    .unwrap();
}
async fn corrupt(holding: &DatabasePool, edition: &str, version: i64) {
    sqlx::query(
        "UPDATE deployment_editions SET edition=$1,version=$2,updated_at=$3 WHERE company_id='company'",
    )
    .bind(edition)
    .bind(version)
    .bind(NOW)
    .execute(holding.raw())
    .await
    .unwrap();
}
#[tokio::test]
async fn deployment_edition_row_controls_sealed_authority_and_fails_closed() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, _clock) = setup(&control, &holding).await;
            assert_eq!(stored(&holding).await, None);
            admit(&authorizer).await.unwrap();
            plant(&holding, "enterprise", 1).await;
            assert_eq!(stored(&holding).await.as_deref(), Some("enterprise"));
            admit(&authorizer).await.unwrap();
            for invalid in ["admin", "ENTERPRISE", " enterprise", ""] {
                let error = sqlx::query(
                    "UPDATE deployment_editions SET edition=$1 WHERE company_id='company'",
                )
                .bind(invalid)
                .execute(holding.raw())
                .await
                .unwrap_err();
                assert_eq!(
                    error.as_database_error().and_then(|e| e.code()).as_deref(),
                    Some("23514"),
                    "{invalid}"
                );
                assert_eq!(stored(&holding).await.as_deref(), Some("enterprise"));
            }
            let constraint = drop_edition_check(&holding).await;
            corrupt(&holding, "ENTERPRISE", 2).await;
            assert_eq!(stored(&holding).await.as_deref(), Some("ENTERPRISE"));
            code(admit(&authorizer).await, "IAM_AUTHORITY_UNAVAILABLE");
            corrupt(&holding, "community", 3).await;
            restore_edition_check(&holding, &constraint).await;
            assert_eq!(stored(&holding).await.as_deref(), Some("community"));
            admit(&authorizer).await.unwrap();
            sqlx::query("DELETE FROM deployment_editions WHERE company_id='company'")
                .execute(holding.raw())
                .await
                .unwrap();
            assert_eq!(stored(&holding).await, None);
            admit(&authorizer).await.unwrap();
        })
        .await;
    })
    .await;
}
#[tokio::test]
async fn deployment_edition_row_controls_queued_authority_and_fails_closed() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (authorizer, clock) = setup(&control, &holding).await;
            queue_from_current(authorizer.as_ref()).await;
            let queued = PgQueuedWorkAuthorizer::new(
                control.clone(),
                holding.clone(),
                HoldingId::new("h001").unwrap(),
                clock,
                holding_registry(),
            );
            assert_eq!(stored(&holding).await, None);
            queued_admit(&queued).await.unwrap();
            plant(&holding, "enterprise", 1).await;
            assert_eq!(stored(&holding).await.as_deref(), Some("enterprise"));
            queued_admit(&queued).await.unwrap();
            let constraint = drop_edition_check(&holding).await;
            corrupt(&holding, "admin", 2).await;
            assert_eq!(stored(&holding).await.as_deref(), Some("admin"));
            code(queued_admit(&queued).await, "IAM_AUTHORITY_UNAVAILABLE");
            corrupt(&holding, "community", 3).await;
            restore_edition_check(&holding, &constraint).await;
            assert_eq!(stored(&holding).await.as_deref(), Some("community"));
            queued_admit(&queued).await.unwrap();
        })
        .await;
    })
    .await;
}
#[tokio::test]
async fn granted_enterprise_permission_follows_deployment_edition_on_both_paths() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(3, move |holding| async move {
            let (authorizer, clock) = setup_with_permissions(
                &control,
                &holding,
                &["finance.read", "finance.write", "module.finance.read", ENTERPRISE_PERMISSION],
            ).await;
            assert_enterprise_grant(&holding).await;
            queue_from_current(authorizer.as_ref()).await;
            let queued = PgQueuedWorkAuthorizer::new(
                control.clone(),
                holding.clone(),
                HoldingId::new("h001").unwrap(),
                clock,
                holding_registry(),
            );
            assert_eq!(stored(&holding).await, None);
            code(enterprise_admit(&authorizer).await, "PERMISSION_REQUIRED");
            code(queued_enterprise_admit(&queued).await, "PERMISSION_REQUIRED");
            admit(&authorizer).await.unwrap();
            queued_admit(&queued).await.unwrap();
            plant(&holding, "enterprise", 1).await;
            assert_eq!(stored(&holding).await.as_deref(), Some("enterprise"));
            enterprise_admit(&authorizer).await.unwrap();
            queued_enterprise_admit(&queued).await.unwrap();
            admit(&authorizer).await.unwrap();
            queued_admit(&queued).await.unwrap();
            plant(&holding, "community", 2).await;
            assert_eq!(stored(&holding).await.as_deref(), Some("community"));
            code(enterprise_admit(&authorizer).await, "PERMISSION_REQUIRED");
            code(queued_enterprise_admit(&queued).await, "PERMISSION_REQUIRED");
            admit(&authorizer).await.unwrap();
            queued_admit(&queued).await.unwrap();
            sqlx::query("DELETE FROM deployment_editions WHERE company_id='company'")
                .execute(holding.raw())
                .await
                .unwrap();
            assert_eq!(stored(&holding).await, None);
            code(enterprise_admit(&authorizer).await, "PERMISSION_REQUIRED");
            code(queued_enterprise_admit(&queued).await, "PERMISSION_REQUIRED");
            admit(&authorizer).await.unwrap();
            queued_admit(&queued).await.unwrap();
        })
        .await;
    })
    .await;
}
