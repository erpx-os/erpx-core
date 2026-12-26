//! Postgres proof of the native Inbox page per-row drop mapping.
//!
//! A denied source (403/404 from its owner delegate) disappears from the
//! page instead of failing it — the native mirror of the retained
//! TypeScript per-row catch. Storage/transaction/Unavailable errors still
//! fail the whole page.
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_collaboration_server::public::inbox::{
    InboxNotificationQuery, InboxScope, InboxTarget, InboxTargetFuture, InboxTargetPort,
    PgInboxTargets, PgInboxUnit,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

struct DropProbe;

impl InboxTargetPort for DropProbe {
    fn target<'a>(
        &'a mut self,
        _connection: &'a mut sqlx::PgConnection,
        _company_id: &'a str,
        _user_id: &'a str,
        source_type: &'a str,
        source_id: &'a str,
        _source_version: i64,
    ) -> InboxTargetFuture<'a> {
        Box::pin(async move {
            match source_type {
                "task" => Ok(Some(InboxTarget {
                    href: Some(format!("/ok/{source_id}")),
                    source: None,
                })),
                "leave" => Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "PERMISSION_REQUIRED",
                    "Your selected role does not grant this permission.",
                )),
                "expense" => Err(BusinessError::new(
                    FailureKind::NotFound,
                    "GONE_NOT_FOUND",
                    "Gone.",
                )),
                // Unsupported projection types drop like the retained
                // TypeScript `else continue`, by exact code (kind stays
                // Unavailable so port misconfiguration still fails loud).
                "roster_week" => Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "INBOX_TARGET_SOURCE_UNSUPPORTED",
                    "This Inbox source is not part of the retained projection.",
                )),
                _ => Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "PROBE_UNAVAILABLE",
                    "Probe boiling.",
                )),
            }
        })
    }
}

async fn seed(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES \
         ('co','company','co','Co',NULL,'co',NULL,'active'); \
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','reader','Reader',false,1,'active') ON CONFLICT DO NOTHING; \
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','reader',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0) ON CONFLICT DO NOTHING; \
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES \
         ('grant-1','user-1','reader','[]','co',0,9007199254740991,1,'holding'); \
         INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at) VALUES \
         ('evt-ok','co','key-ok','task','ok-1',1,'work','ok',3), \
         ('evt-denied','co','key-denied','leave','denied-1',1,'work','denied',2), \
         ('evt-gone','co','key-gone','expense','gone-1',1,'work','gone',1), \
         ('evt-mystery','co','key-mystery','roster_week','mystery-1',1,'work','mystery',4); \
         INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES \
         ('del-ok','evt-ok','co','user-1',3), \
         ('del-denied','evt-denied','co','user-1',2), \
         ('del-gone','evt-gone','co','user-1',1), \
         ('del-mystery','evt-mystery','co','user-1',4)",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn page(
    pool: DatabasePool,
) -> Result<
    erpx_collaboration_server::public::inbox::InboxPageData,
    PgTransactionError<BusinessError>,
> {
    page_with_limit(pool, 10).await
}

async fn page_with_limit(
    pool: DatabasePool,
    limit: usize,
) -> Result<
    erpx_collaboration_server::public::inbox::InboxPageData,
    PgTransactionError<BusinessError>,
> {
    PgUnitOfWork::new(pool)
        .run_once(TransactionOptions::default(), move |connection| {
            Box::pin(async move {
                let scope = InboxScope::new("co", "user-1", "grant-1", 1)
                    .map_err(PgTransactionError::Business)?
                    .assignment_version(1);
                let mut targets = PgInboxTargets::with_delegate(None, None, DropProbe);
                let mut unit = PgInboxUnit::new(connection, scope, &mut targets);
                unit.notifications(InboxNotificationQuery {
                    view: None,
                    category: None,
                    search: String::new(),
                    cursor: None,
                    limit,
                })
                .await
            })
        })
        .await
}

async fn page_as(
    pool: DatabasePool,
    company_id: String,
    version: Option<i64>,
) -> Result<
    erpx_collaboration_server::public::inbox::InboxPageData,
    PgTransactionError<BusinessError>,
> {
    PgUnitOfWork::new(pool)
        .run_once(TransactionOptions::default(), move |connection| {
            Box::pin(async move {
                let scope = InboxScope::new(company_id, "user-1", "grant-1", 1)
                    .map_err(PgTransactionError::Business)?;
                let scope = match version {
                    Some(version) => scope.assignment_version(version),
                    None => scope,
                };
                let mut targets = PgInboxTargets::with_delegate(None, None, DropProbe);
                let mut unit = PgInboxUnit::new(connection, scope, &mut targets);
                unit.notifications(InboxNotificationQuery {
                    view: None,
                    category: None,
                    search: String::new(),
                    cursor: None,
                    limit: 10,
                })
                .await
            })
        })
        .await
}

async fn scoped_page(
    pool: DatabasePool,
    assignment: String,
    version: i64,
    pinned: Option<String>,
) -> Result<
    erpx_collaboration_server::public::inbox::InboxPageData,
    PgTransactionError<BusinessError>,
> {
    PgUnitOfWork::new(pool)
        .run_once(TransactionOptions::default(), move |connection| {
            Box::pin(async move {
                let scope = InboxScope::new("co", "user-1", assignment, 1)
                    .map_err(PgTransactionError::Business)?
                    .assignment_version(version);
                let mut targets = PgInboxTargets::with_delegate(None, None, DropProbe)
                    .assignment(pinned.as_deref());
                let mut unit = PgInboxUnit::new(connection, scope, &mut targets);
                unit.notifications(InboxNotificationQuery {
                    view: None,
                    category: None,
                    search: String::new(),
                    cursor: None,
                    limit: 10,
                })
                .await
            })
        })
        .await
}

#[tokio::test]
async fn denied_rows_drop_instead_of_failing_the_page() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let data = page(pool.clone()).await.unwrap();
        assert_eq!(data.items.len(), 1, "only the resolved row survives");
        assert_eq!(data.items[0].source_type, "task");
        assert_eq!(data.items[0].source_id, "ok-1");
        assert_eq!(data.items[0].href.as_deref(), Some("/ok/ok-1"));
        assert!(!data.has_more);
    })
    .await;
}

#[tokio::test]
async fn summary_counts_only_visible_rows() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let summary = PgUnitOfWork::new(pool.clone())
            .run_once(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    let scope = InboxScope::new("co", "user-1", "grant-1", 1)
                        .map_err(PgTransactionError::Business)?
                        .assignment_version(1);
                    let mut targets = PgInboxTargets::with_delegate(None, None, DropProbe);
                    let mut unit = PgInboxUnit::new(connection, scope, &mut targets);
                    unit.summary().await
                })
            })
            .await
            .unwrap();
        // Denied, missing and unknown rows drop out of the badge count like
        // the retained summary walks filtered pages.
        assert_eq!(summary.unread, 1);
        assert_eq!(summary.categories.work, 1);
    })
    .await;
}

#[tokio::test]
async fn unavailable_rows_still_fail_the_page() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at) VALUES \
             ('evt-broken','co','key-broken','overtime','broken-1',1,'work','broken',4); \
             INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES \
             ('del-broken','evt-broken','co','user-1',4)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let error = page(pool.clone()).await.expect_err("unavailable must fail");
        match error {
            PgTransactionError::Business(error) => assert_eq!(error.code, "PROBE_UNAVAILABLE"),
            other => panic!("expected the probe business error, got {other:?}"),
        }
    })
    .await;
}

#[tokio::test]
async fn dropped_rows_refill_across_batches() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        // 101 denied rows (newest) plus one visible row (oldest): with the
        // 100-row batch size the visible row only surfaces via refill.
        let mut events = String::from(
            "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at) VALUES ",
        );
        let mut deliveries = String::from(
            "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES ",
        );
        for i in 0..101 {
            events.push_str(&format!(
                "('evt-d{i}','co','key-d{i}','leave','denied-{i}',1,'work','denied',{t}),",
                t = 1000 - i
            ));
            deliveries.push_str(&format!("('del-d{i}','evt-d{i}','co','user-1',{t}),", t = 1000 - i));
        }
        events.push_str("('evt-old','co','key-old','task','old-1',1,'work','old',1);");
        deliveries.push_str("('del-old','evt-old','co','user-1',1);");
        sqlx::raw_sql(Box::leak(format!("{events} {deliveries}").into_boxed_str()) as &'static str)
            .execute(pool.raw())
            .await
            .unwrap();
        let data = page_with_limit(pool.clone(), 10).await.unwrap();
        assert_eq!(data.items.len(), 2, "refill fills past the denied batch");
        assert!(data.items.iter().any(|item| item.source_id == "old-1"));
        assert!(data.items.iter().any(|item| item.source_id == "ok-1"));
        assert!(!data.has_more);
    })
    .await;
}

#[tokio::test]
async fn unpinned_assignment_version_succeeds_and_stale_fails_closed() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        let data = page_as(pool.clone(), "co".to_owned(), None).await.unwrap();
        assert_eq!(data.items.len(), 1, "only the own-tenant row survives");
        let error = page_as(pool.clone(), "co".to_owned(), Some(99))
            .await
            .expect_err("stale version must fail closed");
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.kind, FailureKind::Conflict);
                assert_eq!(error.code, "INBOX_SOURCE_CHANGED");
            }
            other => panic!("expected the source-changed business error, got {other:?}"),
        }
    })
    .await;
}

#[tokio::test]
async fn other_tenant_rows_never_disclose() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at) VALUES \
             ('evt-x','co2','key-x','task','x-1',1,'work','secret',9); \
             INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at) VALUES \
             ('del-x','evt-x','co2','user-1',9)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let data = page(pool.clone()).await.unwrap();
        assert_eq!(data.items.len(), 1, "only the own-tenant row survives");
        assert!(data.items.iter().all(|item| item.source_id != "x-1"));
        let error = page_as(pool.clone(), "co2".to_owned(), Some(1))
            .await
            .expect_err("foreign tenant scope must fail closed");
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.kind, FailureKind::Forbidden);
                assert_eq!(error.code, "MEMBERSHIP_REQUIRED");
            }
            other => panic!("expected the membership business error, got {other:?}"),
        }
    })
    .await;
}

#[tokio::test]
async fn pinned_assignment_drops_after_revocation_despite_higher_version() {
    fixture::with_database(2, |pool| async move {
        seed(&pool).await;
        sqlx::raw_sql(
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES \
             ('grant-1b','user-1','reader','[]','co',0,9007199254740991,2,'holding')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let data = scoped_page(
            pool.clone(),
            "grant-1b".to_owned(),
            2,
            Some("grant-1".to_owned()),
        )
        .await
        .unwrap();
        assert_eq!(data.items.len(), 1, "pinned grant-1 resolves over grant-1b");
        assert_eq!(data.items[0].source_id, "ok-1");
        assert_eq!(data.items[0].href.as_deref(), Some("/ok/ok-1"));
        sqlx::query(
            "UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='grant-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let data = scoped_page(
            pool.clone(),
            "grant-1b".to_owned(),
            2,
            Some("grant-1".to_owned()),
        )
        .await
        .unwrap();
        assert_eq!(
            data.items.len(),
            0,
            "revoked pinned assignment drops the row despite active grant-1b"
        );
        assert!(!data.has_more);
        let data = scoped_page(pool.clone(), "grant-1b".to_owned(), 2, None)
            .await
            .unwrap();
        assert_eq!(data.items.len(), 1, "unpinned targets resolve via grant-1b");
        assert_eq!(data.items[0].source_id, "ok-1");
        assert_eq!(data.items[0].href.as_deref(), Some("/ok/ok-1"));
    })
    .await;
}
