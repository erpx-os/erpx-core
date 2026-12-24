use erpx_identity_access_server::public::field_sharing::{
    AppGrantBatch, AppGrantBatchOutcome, AppGrantChange, DecidePair, FieldClass,
    FieldSharingError, FieldSharingKey, InstallationId, InstallationPair,
    InstallationPairRepository, PairAppGrant, PairAppGrantRepository, PairDirection, PairState,
    PgFieldSharing, ProjectedField, ProposePair, PublicationRegistry, PublishedField,
    SharingDecision, SharingDisposition, SnapshotFreshness,
    admit_pair_app_traffic, apply_pair_app_grant_batch, decide_installation_pair,
    field_sharing_decision, pair_app_grant_revision, project_publication,
    propose_installation_pair, revoke_installation_pair,
};
use erpx_identity_access_server::public::permission_catalog::{
    PermissionAvailability, PermissionCatalog, PermissionEdition, PermissionMetadata,
    PermissionNamespace,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabaseConfig, DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, PoolLimits,
    TransactionOptions, connect_pool, load_migrations, migrate_database,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, HoldingId, RecordId, UserId};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, postgres::PgConnectOptions};
use std::{
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

fn revision() -> String {
    "a".repeat(64)
}

fn fingerprint() -> String {
    "b".repeat(64)
}

fn pair_id() -> RecordId {
    RecordId::new("pair-1").unwrap()
}

fn propose() -> ProposePair {
    ProposePair {
        id: pair_id(),
        holding_id: HoldingId::new("holding-1").unwrap(),
        company_id: CompanyId::new("company-1").unwrap(),
        initiator_company_id: CompanyId::new("company-1").unwrap(),
        peer_company_id: CompanyId::new("company-1").unwrap(),
        initiator_installation_id: InstallationId::new("install-a").unwrap(),
        peer_installation_id: InstallationId::new("install-b").unwrap(),
        peer_fingerprint: fingerprint(),
        confirmed_fingerprint: fingerprint(),
        agreement_ref: "agreement-1".to_owned(),
        grant_revision: revision(),
        initiator_person_id: "person-initiator".to_owned(),
        initiator_user_id: UserId::new("user-initiator").unwrap(),
        proposed_at: 100,
        effective_at: None,
        expires_at: Some(1_000_000),
    }
}

fn decide() -> DecidePair {
    DecidePair {
        approver_person_id: "person-peer".to_owned(),
        approver_user_id: UserId::new("user-peer").unwrap(),
        peer_fingerprint: fingerprint(),
        peer_grant_revision: revision(),
        expected_version: 1,
    }
}

fn catalog() -> PermissionCatalog {
    let permission = |id: &str| PermissionMetadata {
        id: id.to_owned(),
        label: id.to_owned(),
        module: "crm".to_owned(),
        roles: Vec::new(),
        conditions: Vec::new(),
        risk: "normal".to_owned(),
        availability: PermissionAvailability::Live,
        edition: PermissionEdition::Community,
        namespace: PermissionNamespace::Customer,
        permitted_scopes: None,
        identity_based: false,
    };
    PermissionCatalog::new(vec![permission("module.crm.read"), permission("pos.sell")]).unwrap()
}

fn business_code(error: &FieldSharingError) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(error) => panic!("unexpected persistence failure: {error}"),
    }
}

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
    let files = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &files)
        .await
        .unwrap();
}

async fn run_propose(
    pool: &DatabasePool,
    input: ProposePair,
) -> Result<InstallationPair, FieldSharingError> {
    PgUnitOfWork::new(pool.clone())
        .run::<InstallationPair, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let input = input.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    propose_installation_pair(&mut repository, input).await
                })
            },
        )
        .await
}

async fn run_decide(
    pool: &DatabasePool,
    input: DecidePair,
) -> Result<InstallationPair, FieldSharingError> {
    PgUnitOfWork::new(pool.clone())
        .run::<InstallationPair, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let input = input.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    decide_installation_pair(&mut repository, "pair-1", &input, 200).await
                })
            },
        )
        .await
}

async fn reread_pair(pool: &DatabasePool) -> Option<InstallationPair> {
    PgUnitOfWork::new(pool.clone())
        .run::<Option<InstallationPair>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    InstallationPairRepository::load_pair(&mut repository, "pair-1").await
                })
            },
        )
        .await
        .unwrap()
}

async fn run_decide_named(
    pool: &DatabasePool,
    pair: &str,
    input: DecidePair,
    now: i64,
) -> Result<InstallationPair, FieldSharingError> {
    let pair = pair.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<InstallationPair, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let input = input.clone();
                let pair = pair.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    decide_installation_pair(&mut repository, &pair, &input, now).await
                })
            },
        )
        .await
}

async fn run_revoke_named(
    pool: &DatabasePool,
    pair: &str,
    expected_version: i64,
    now: i64,
) -> Result<InstallationPair, FieldSharingError> {
    let pair = pair.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<InstallationPair, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let pair = pair.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    revoke_installation_pair(&mut repository, &pair, expected_version, now).await
                })
            },
        )
        .await
}

async fn run_save_named(
    pool: &DatabasePool,
    pair: InstallationPair,
) -> Result<InstallationPair, FieldSharingError> {
    PgUnitOfWork::new(pool.clone())
        .run::<InstallationPair, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let pair = pair.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    repository.save_pair(&pair).await
                })
            },
        )
        .await
}

async fn reread_named(pool: &DatabasePool, pair: &str) -> Option<InstallationPair> {
    let pair = pair.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Option<InstallationPair>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let pair = pair.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    InstallationPairRepository::load_pair(&mut repository, &pair).await
                })
            },
        )
        .await
        .unwrap()
}

async fn pair_tombstone(pool: &DatabasePool, pair: &str) -> Option<(String, String, i64, String)> {
    sqlx::query(
        "SELECT approver_person_id,reason,revoked_at,grant_revision \
         FROM installation_pair_field_revocations WHERE pair_id=$1 AND scope='pair'",
    )
    .bind(pair)
    .fetch_optional(pool.raw())
    .await
    .unwrap()
    .map(|row| {
        (
            row.try_get("approver_person_id").unwrap(),
            row.try_get("reason").unwrap(),
            row.try_get("revoked_at").unwrap(),
            row.try_get("grant_revision").unwrap(),
        )
    })
}

async fn grant_count(pool: &DatabasePool, pair: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM installation_pair_app_grants WHERE pair_id=$1",
    )
    .bind(pair)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn run_batch(
    pool: &DatabasePool,
    batch: AppGrantBatch,
) -> Result<AppGrantBatchOutcome, FieldSharingError> {
    PgUnitOfWork::new(pool.clone())
        .run::<AppGrantBatchOutcome, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let batch = batch.clone();
                Box::pin(async move {
                    let catalog = catalog();
                    let mut repository = PgFieldSharing::new(connection);
                    apply_pair_app_grant_batch(&mut repository, &catalog, &batch, 300).await
                })
            },
        )
        .await
}

async fn run_admit(
    pool: &DatabasePool,
    package_id: &str,
    direction: PairDirection,
) -> Result<(), FieldSharingError> {
    let package_id = package_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let package_id = package_id.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    admit_pair_app_traffic(&mut repository, "pair-1", &package_id, direction, 300)
                        .await
                })
            },
        )
        .await
}

async fn read_grants(pool: &DatabasePool) -> Vec<PairAppGrant> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<PairAppGrant>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    repository.load_app_grants("pair-1").await
                })
            },
        )
        .await
        .unwrap()
}

async fn run_decision(
    pool: &DatabasePool,
    key: FieldSharingKey,
) -> Result<SharingDecision, FieldSharingError> {
    PgUnitOfWork::new(pool.clone())
        .run::<SharingDecision, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let key = key.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    field_sharing_decision(
                        &mut repository,
                        "pair-1",
                        &key,
                        "contact",
                        &revision(),
                        200,
                    )
                    .await
                })
            },
        )
        .await
}

async fn load_registry(
    pool: &DatabasePool,
    pair: InstallationPair,
    freshness: SnapshotFreshness,
) -> PublicationRegistry {
    PgUnitOfWork::new(pool.clone())
        .run::<PublicationRegistry, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let pair = pair.clone();
                let freshness = freshness.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    repository
                        .load_publication_registry(
                            &pair,
                            &InstallationId::new("install-a").unwrap(),
                            &InstallationId::new("install-b").unwrap(),
                            freshness,
                        )
                        .await
                })
            },
        )
        .await
        .unwrap()
}

async fn raw_grant(pool: &DatabasePool, package_id: &str) -> String {
    sqlx::query_scalar::<_, String>(
        "SELECT row_to_json(t)::text FROM (SELECT pair_id,package_id,directions,permission_ids,\
         grant_revision,state,version,created_at,updated_at \
         FROM installation_pair_app_grants WHERE pair_id='pair-1' AND package_id=$1) t",
    )
    .bind(package_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

fn key(field_id: &str) -> FieldSharingKey {
    FieldSharingKey {
        app_id: "crm".to_owned(),
        module_id: "crm".to_owned(),
        record_type: "customer".to_owned(),
        field_id: field_id.to_owned(),
    }
}

fn entry(field_id: &str, sharing: SharingDisposition, kind: FieldClass) -> PublishedField {
    PublishedField {
        key: key(field_id),
        sharing,
        purpose: "contact".to_owned(),
        kind,
        effective_at: 150,
    }
}

fn with_database<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    sqlx::test_block_on(async move {
        let admin_url = std::env::var("ERPX_TEST_ADMIN_URL")
            .expect("ERPX_TEST_ADMIN_URL required for isolated native Postgres tests");
        let admin_options = PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        assert_eq!(admin_options.get_host(), "127.0.0.1");
        assert!(matches!(admin_options.get_port(), 5432 | 49152));
        assert_eq!(admin_options.get_database(), Some("postgres"));
        assert_eq!(admin_options.get_username(), "erpx_test_admin");
        let mut admin = PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        static NEXT_DATABASE: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "{}{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_DATABASE.fetch_add(1, Ordering::SeqCst)
        );
        let name = format!("erpx_dev_rust_fieldshare_{token}");
        let lease = format!("erpx-rust-field-sharing-test:{token}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!(
            "REVOKE CONNECT ON DATABASE \"{name}\" FROM PUBLIC; COMMENT ON DATABASE \"{name}\" IS '{lease}'"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        test(pool.clone()).await;
        pool.close().await;
        let ownership = sqlx::query(
            "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease FROM pg_database WHERE datname=$1",
        )
        .bind(&name)
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
        assert_eq!(ownership.get::<String, _>("lease"), lease);
        for attempt in 0..30 {
            match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
                .execute(&mut admin)
                .await
            {
                Ok(_) => break,
                Err(error)
                    if error.as_database_error().and_then(|e| e.code()).as_deref()
                        == Some("55006")
                        && attempt < 29 =>
                {
                    std::thread::sleep(Duration::from_millis(100))
                }
                Err(error) => panic!(
                    "owned test database cleanup failed (SQLSTATE {:?})",
                    error.as_database_error().and_then(|e| e.code())
                ),
            }
        }
    });
}

#[test]
fn field_sharing_persistence_pair_grants_register_and_projection() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;

            let proposed = run_propose(&pool, propose()).await.unwrap();
            assert_eq!(proposed.state, PairState::Proposed);
            assert_eq!(proposed.version, 1);
            assert_eq!(reread_pair(&pool).await, Some(proposed.clone()));

            let active = run_decide(&pool, decide()).await.unwrap();
            assert_eq!(active.state, PairState::Active);
            assert_eq!(active.version, 2);
            assert_eq!(reread_pair(&pool).await, Some(active.clone()));

            let empty = pair_app_grant_revision(&pair_id(), &[]).unwrap();
            let first = AppGrantBatch {
                pair_id: pair_id(),
                expected_revision: empty.clone(),
                changes: vec![AppGrantChange::Upsert {
                    package_id: "crm".to_owned(),
                    directions: vec![PairDirection::Send],
                    permission_ids: vec!["module.crm.read".to_owned()],
                    expected_version: 0,
                }],
                idempotency_key: "app-grant-key-0001".to_owned(),
            };
            let outcome = run_batch(&pool, first.clone()).await.unwrap();
            assert_eq!(outcome.grants.len(), 1);
            assert_eq!(outcome.grants[0].version, 1);
            assert_eq!(read_grants(&pool).await, outcome.grants);
            run_admit(&pool, "crm", PairDirection::Send).await.unwrap();
            let error = run_admit(&pool, "crm", PairDirection::Transact)
                .await
                .unwrap_err();
            assert_eq!(business_code(&error), "PAIR_APP_DIRECTION_DENIED");

            let replayed = run_batch(&pool, first).await.unwrap();
            assert_eq!(replayed, outcome);
            assert_eq!(read_grants(&pool).await, outcome.grants);

            let conflict_batch = AppGrantBatch {
                pair_id: pair_id(),
                expected_revision: empty,
                changes: vec![AppGrantChange::Upsert {
                    package_id: "crm".to_owned(),
                    directions: vec![PairDirection::Transact],
                    permission_ids: vec!["module.crm.read".to_owned()],
                    expected_version: 0,
                }],
                idempotency_key: "app-grant-key-0001".to_owned(),
            };
            let error = run_batch(&pool, conflict_batch).await.unwrap_err();
            assert_eq!(business_code(&error), "PAIR_APP_GRANT_IDEMPOTENCY_CONFLICT");
            assert_eq!(read_grants(&pool).await, outcome.grants);

            let second_revision = pair_app_grant_revision(&pair_id(), &outcome.grants).unwrap();
            let second = AppGrantBatch {
                pair_id: pair_id(),
                expected_revision: second_revision,
                changes: vec![
                    AppGrantChange::Upsert {
                        package_id: "crm".to_owned(),
                        directions: vec![PairDirection::Send, PairDirection::Transact],
                        permission_ids: vec!["module.crm.read".to_owned()],
                        expected_version: 1,
                    },
                    AppGrantChange::Upsert {
                        package_id: "pos".to_owned(),
                        directions: vec![PairDirection::Send],
                        permission_ids: vec!["pos.sell".to_owned()],
                        expected_version: 0,
                    },
                ],
                idempotency_key: "app-grant-key-0002".to_owned(),
            };
            let outcome2 = run_batch(&pool, second).await.unwrap();
            assert_eq!(outcome2.grants.len(), 2);
            assert_eq!(read_grants(&pool).await, outcome2.grants);
            let pos_before = raw_grant(&pool, "pos").await;

            let third_revision =
                pair_app_grant_revision(&pair_id(), &outcome2.grants).unwrap();
            let third = AppGrantBatch {
                pair_id: pair_id(),
                expected_revision: third_revision,
                changes: vec![AppGrantChange::Revoke {
                    package_id: "crm".to_owned(),
                    expected_version: 2,
                }],
                idempotency_key: "app-grant-key-0003".to_owned(),
            };
            let outcome3 = run_batch(&pool, third).await.unwrap();
            let crm = outcome3
                .grants
                .iter()
                .find(|grant| grant.package_id == "crm")
                .unwrap();
            assert_eq!(crm.version, 3);
            assert_eq!(crm.state.as_str(), "revoked");
            assert_eq!(raw_grant(&pool, "pos").await, pos_before);
            assert_eq!(read_grants(&pool).await, outcome3.grants);
            let error = run_admit(&pool, "crm", PairDirection::Send)
                .await
                .unwrap_err();
            assert_eq!(business_code(&error), "PAIR_APP_GRANT_REVOKED");
            run_admit(&pool, "pos", PairDirection::Send).await.unwrap();

            sqlx::query(
                "INSERT INTO installation_pair_field_sharing(pair_id,app_id,module_id,record_type,\
                 field_id,sharing,purpose,approver_person_id,effective_at,grant_revision,version,\
                 created_at,updated_at,field_class,fresh_until) VALUES \
                 ('pair-1','crm','crm','customer','customer.phone','shareable','contact',\
                 'person-peer',150,$1,1,100,100,'normal',2000000),\
                 ('pair-1','crm','crm','customer','customer.secret','shareable','contact',\
                 'person-peer',150,$1,1,100,100,NULL,2000000),\
                 ('pair-1','crm','crm','customer','customer.core','shareable','contact',\
                 'person-peer',150,$1,1,100,100,'core',2000000)",
            )
            .bind(revision())
            .execute(pool.raw())
            .await
            .unwrap();

            let decision = run_decision(&pool, key("customer.phone")).await.unwrap();
            assert_eq!(decision, SharingDecision::Share);

            let freshness = SnapshotFreshness {
                source_installation_id: InstallationId::new("install-a").unwrap(),
                version: 1,
                captured_at: 150,
                fresh_until: 1_000_000,
                digest: "c".repeat(64),
            };
            let registry = load_registry(&pool, active.clone(), freshness).await;
            let expected = vec![
                entry("customer.core", SharingDisposition::Shareable, FieldClass::Core),
                entry(
                    "customer.phone",
                    SharingDisposition::Shareable,
                    FieldClass::Normal,
                ),
                entry("customer.secret", SharingDisposition::Shareable, FieldClass::Core),
            ];
            assert_eq!(registry.fields.len(), expected.len());
            for field in &expected {
                assert!(registry.fields.contains(field), "{field:?}");
            }
            assert_eq!(registry.freshness.fresh_until, 1_000_000);

            let projected = project_publication(
                &active,
                &registry,
                "contact",
                200,
                &[
                    (key("customer.phone"), "555-0100".to_owned()),
                    (key("customer.secret"), "hidden".to_owned()),
                    (key("customer.core"), "core-value".to_owned()),
                    (key("customer.email"), "a@example.test".to_owned()),
                ],
            )
            .unwrap();
            assert_eq!(
                projected,
                vec![ProjectedField {
                    key: key("customer.phone"),
                    value: "555-0100".to_owned(),
                    masked: false,
                }]
            );
            assert!(projected.iter().all(|field| {
                field.key != key("customer.secret")
                    && field.key != key("customer.core")
                    && field.key != key("customer.email")
                    && field.value != "hidden"
                    && field.value != "core-value"
                    && field.value != "a@example.test"
            }));
        })
    });
}

#[test]
fn proposed_pair_revoke_over_postgres_writes_initiator_tombstone() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;

            let proposed = run_propose(&pool, propose()).await.unwrap();
            assert_eq!(proposed.state, PairState::Proposed);
            assert_eq!(proposed.version, 1);
            assert_eq!(proposed.peer_approver_person_id, None);

            let revoked = run_revoke_named(&pool, "pair-1", 1, 5000).await.unwrap();
            assert_eq!(revoked.state, PairState::Revoked);
            assert_eq!(revoked.version, 2);
            assert_eq!(revoked.terminal_at, Some(5000));
            assert_eq!(revoked.peer_approver_person_id, None);
            assert_eq!(reread_named(&pool, "pair-1").await, Some(revoked.clone()));
            assert_eq!(
                pair_tombstone(&pool, "pair-1").await,
                Some((
                    "person-initiator".to_owned(),
                    "pair-revoked".to_owned(),
                    5000,
                    revision(),
                ))
            );

            let mut second = propose();
            second.id = RecordId::new("pair-2").unwrap();
            run_propose(&pool, second).await.unwrap();
            let active = run_decide_named(&pool, "pair-2", decide(), 200)
                .await
                .unwrap();
            assert_eq!(active.state, PairState::Active);
            let revoked_active = run_revoke_named(&pool, "pair-2", 2, 6000).await.unwrap();
            assert_eq!(revoked_active.state, PairState::Revoked);
            assert_eq!(revoked_active.version, 3);
            assert_eq!(
                pair_tombstone(&pool, "pair-2").await,
                Some((
                    "person-peer".to_owned(),
                    "pair-revoked".to_owned(),
                    6000,
                    revision(),
                ))
            );

            let mut third = propose();
            third.id = RecordId::new("pair-3").unwrap();
            let proposed_third = run_propose(&pool, third).await.unwrap();
            let mut forged = proposed_third.clone();
            forged.state = PairState::Revoked;
            forged.version = 2;
            forged.terminal_at = Some(5000);
            forged.peer_approver_person_id = Some("person-other".to_owned());
            let error = run_save_named(&pool, forged).await.unwrap_err();
            assert_eq!(business_code(&error), "FIELD_REVOCATION_INVALID");
            assert_eq!(
                reread_named(&pool, "pair-3").await,
                Some(proposed_third.clone())
            );
            assert_eq!(pair_tombstone(&pool, "pair-3").await, None);
            let revoked_third = run_revoke_named(&pool, "pair-3", 1, 5000).await.unwrap();
            assert_eq!(revoked_third.state, PairState::Revoked);
            assert_eq!(
                pair_tombstone(&pool, "pair-3").await,
                Some((
                    "person-initiator".to_owned(),
                    "pair-revoked".to_owned(),
                    5000,
                    revision(),
                ))
            );

            let real_now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64;
            let mut fourth = propose();
            fourth.id = RecordId::new("pair-4").unwrap();
            run_propose(&pool, fourth).await.unwrap();
            let skewed = run_revoke_named(&pool, "pair-4", 1, real_now + 60_000)
                .await
                .unwrap();
            assert_eq!(skewed.state, PairState::Revoked);
            assert_eq!(skewed.terminal_at, Some(real_now + 60_000));
            assert_eq!(
                pair_tombstone(&pool, "pair-4").await,
                Some((
                    "person-initiator".to_owned(),
                    "pair-revoked".to_owned(),
                    real_now + 60_000,
                    revision(),
                ))
            );

            let mut fifth = propose();
            fifth.id = RecordId::new("pair-5").unwrap();
            let proposed_fifth = run_propose(&pool, fifth).await.unwrap();
            let error = run_revoke_named(&pool, "pair-5", 1, real_now + 3_600_000)
                .await
                .unwrap_err();
            assert_eq!(business_code(&error), "FIELD_REVOCATION_INVALID");
            assert_eq!(
                reread_named(&pool, "pair-5").await,
                Some(proposed_fifth.clone())
            );
            assert_eq!(pair_tombstone(&pool, "pair-5").await, None);
        })
    });
}

#[test]
fn fresh_until_null_and_stale_rows_are_rejected_by_schema() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;

            run_propose(&pool, propose()).await.unwrap();
            let active = run_decide(&pool, decide()).await.unwrap();
            assert_eq!(active.state, PairState::Active);

            let null_row = sqlx::query(
                "INSERT INTO installation_pair_field_sharing(pair_id,app_id,module_id,record_type,\
                 field_id,sharing,purpose,approver_person_id,effective_at,grant_revision,version,\
                 created_at,updated_at,field_class,fresh_until) VALUES \
                 ('pair-1','crm','crm','customer','customer.legacy','shareable','contact',\
                 'person-peer',150,$1,1,100,100,'normal',NULL)",
            )
            .bind(revision())
            .execute(pool.raw())
            .await;
            assert!(null_row.is_err(), "{null_row:?}");

            let stale_row = sqlx::query(
                "INSERT INTO installation_pair_field_sharing(pair_id,app_id,module_id,record_type,\
                 field_id,sharing,purpose,approver_person_id,effective_at,grant_revision,version,\
                 created_at,updated_at,field_class,fresh_until) VALUES \
                 ('pair-1','crm','crm','customer','customer.stale','shareable','contact',\
                 'person-peer',150,$1,1,100,100,'normal',150)",
            )
            .bind(revision())
            .execute(pool.raw())
            .await;
            assert!(stale_row.is_err(), "{stale_row:?}");

            sqlx::query(
                "INSERT INTO installation_pair_field_sharing(pair_id,app_id,module_id,record_type,\
                 field_id,sharing,purpose,approver_person_id,effective_at,grant_revision,version,\
                 created_at,updated_at,field_class,fresh_until) VALUES \
                 ('pair-1','crm','crm','customer','customer.phone','shareable','contact',\
                 'person-peer',150,$1,1,100,100,'normal',2000000)",
            )
            .bind(revision())
            .execute(pool.raw())
            .await
            .unwrap();

            let decision = run_decision(&pool, key("customer.phone")).await.unwrap();
            assert_eq!(decision, SharingDecision::Share);

            let freshness = SnapshotFreshness {
                source_installation_id: InstallationId::new("install-a").unwrap(),
                version: 1,
                captured_at: 150,
                fresh_until: 1_000_000,
                digest: "c".repeat(64),
            };
            let registry = load_registry(&pool, active.clone(), freshness).await;
            assert_eq!(registry.fields.len(), 1);
            assert_eq!(registry.fields[0].key, key("customer.phone"));
            assert_eq!(registry.freshness.fresh_until, 1_000_000);
        })
    });
}

#[test]
fn expired_proposal_never_activates_and_duplicate_confirmation_is_rejected() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;

            let mut input = propose();
            input.id = RecordId::new("pair-6").unwrap();
            let proposed = run_propose(&pool, input).await.unwrap();
            assert_eq!(proposed.state, PairState::Proposed);
            assert_eq!(proposed.version, 1);
            assert_eq!(proposed.proposed_at, 100);
            assert_eq!(proposed.expires_at, Some(1_000_000));

            let error = run_decide_named(&pool, "pair-6", decide(), 1_000_000)
                .await
                .unwrap_err();
            assert_eq!(business_code(&error), "INSTALLATION_PAIR_PROPOSAL_EXPIRED");
            assert_eq!(reread_named(&pool, "pair-6").await, Some(proposed.clone()));
            assert_eq!(grant_count(&pool, "pair-6").await, 0);

            let error = run_decide_named(&pool, "pair-6", decide(), 2_000_000)
                .await
                .unwrap_err();
            assert_eq!(business_code(&error), "INSTALLATION_PAIR_PROPOSAL_EXPIRED");
            assert_eq!(reread_named(&pool, "pair-6").await, Some(proposed.clone()));
            assert_eq!(grant_count(&pool, "pair-6").await, 0);

            let active = run_decide_named(&pool, "pair-6", decide(), 999_999)
                .await
                .unwrap();
            assert_eq!(active.state, PairState::Active);
            assert_eq!(active.version, 2);
            assert_eq!(active.decided_at, Some(999_999));
            assert_eq!(active.peer_approver_person_id.as_deref(), Some("person-peer"));
            assert_eq!(reread_named(&pool, "pair-6").await, Some(active.clone()));

            let mut duplicate = decide();
            duplicate.expected_version = 2;
            let error = run_decide_named(&pool, "pair-6", duplicate, 999_999)
                .await
                .unwrap_err();
            assert_eq!(business_code(&error), "INSTALLATION_PAIR_STATE_INVALID");
            assert_eq!(reread_named(&pool, "pair-6").await, Some(active));
            assert_eq!(grant_count(&pool, "pair-6").await, 0);
        })
    });
}

#[test]
fn explicit_not_shareable_under_shareable_wildcard_is_not_published() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            run_propose(&pool, propose()).await.unwrap();
            let active = run_decide(&pool, decide()).await.unwrap();
            assert_eq!(active.state, PairState::Active);

            sqlx::query(
                "INSERT INTO installation_pair_field_sharing(pair_id,app_id,module_id,record_type,\
                 field_id,sharing,purpose,approver_person_id,effective_at,grant_revision,version,\
                 created_at,updated_at,field_class,fresh_until) VALUES \
                 ('pair-1','crm','crm','customer','*','shareable','contact',\
                 'person-peer',150,$1,1,100,100,'normal',2000000),\
                 ('pair-1','crm','crm','customer','customer.phone','shareable','contact',\
                 'person-peer',150,$1,1,100,100,'normal',2000000),\
                 ('pair-1','crm','crm','customer','customer.email','shareable_masked','contact',\
                 'person-peer',150,$1,1,100,100,'normal',2000000),\
                 ('pair-1','crm','crm','customer','customer.secret','not_shareable','contact',\
                 'person-peer',150,$1,1,100,100,'normal',2000000)",
            )
            .bind(revision())
            .execute(pool.raw())
            .await
            .unwrap();

            let decision = run_decision(&pool, key("customer.phone")).await.unwrap();
            assert_eq!(decision, SharingDecision::Share);
            let decision = run_decision(&pool, key("customer.email")).await.unwrap();
            assert_eq!(decision, SharingDecision::ShareMasked);
            let error = run_decision(&pool, key("customer.secret"))
                .await
                .unwrap_err();
            assert_eq!(business_code(&error), "FIELD_SHARING_NOT_SHAREABLE");
            let decision = run_decision(&pool, key("customer.other")).await.unwrap();
            assert_eq!(decision, SharingDecision::Share);
            let mut unregistered = key("customer.other");
            unregistered.record_type = "invoice".to_owned();
            let error = run_decision(&pool, unregistered).await.unwrap_err();
            assert_eq!(business_code(&error), "FIELD_SHARING_NOT_REGISTERED");

            let freshness = SnapshotFreshness {
                source_installation_id: InstallationId::new("install-a").unwrap(),
                version: 1,
                captured_at: 150,
                fresh_until: 1_000_000,
                digest: "c".repeat(64),
            };
            let registry = load_registry(&pool, active.clone(), freshness).await;
            let expected = vec![
                entry("*", SharingDisposition::Shareable, FieldClass::Normal),
                entry(
                    "customer.email",
                    SharingDisposition::ShareableMasked,
                    FieldClass::Normal,
                ),
                entry(
                    "customer.phone",
                    SharingDisposition::Shareable,
                    FieldClass::Normal,
                ),
                entry(
                    "customer.secret",
                    SharingDisposition::NotShareable,
                    FieldClass::Normal,
                ),
            ];
            assert_eq!(registry.fields.len(), expected.len());
            for field in &expected {
                assert!(registry.fields.contains(field), "{field:?}");
            }
            assert_eq!(registry.freshness.fresh_until, 1_000_000);

            let projected = project_publication(
                &active,
                &registry,
                "contact",
                200,
                &[
                    (key("customer.secret"), "hidden".to_owned()),
                    (key("customer.phone"), "555-0100".to_owned()),
                    (key("customer.email"), "a@example.test".to_owned()),
                ],
            )
            .unwrap();
            assert_eq!(
                projected,
                vec![
                    ProjectedField {
                        key: key("customer.phone"),
                        value: "555-0100".to_owned(),
                        masked: false,
                    },
                    ProjectedField {
                        key: key("customer.email"),
                        value: "a@example.test".to_owned(),
                        masked: true,
                    },
                ]
            );
            assert!(
                projected
                    .iter()
                    .all(|field| field.key != key("customer.secret") && field.value != "hidden")
            );
        })
    });
}
