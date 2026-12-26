use erpx_identity_access_server::public::field_sharing::{
    CentralCopyRetention, DecidePair, FieldAccess, FieldAccessGrant, FieldClass, FieldDisposition,
    FieldRevocationTombstone, FieldSharingError, FieldSharingKey, FieldSharingPolicy,
    InstallationId, InstallationPair, InstallationPairRepository, PairState, PgFieldSharing,
    ProposePair, RevocationScope, SharingDisposition, admit_field_export, admit_field_read,
    admit_field_read_with_tombstones, admit_field_write, admit_field_write_with_tombstones,
    decide_installation_pair, propose_installation_pair, require_field_not_revoked,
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

fn key(field_id: &str) -> FieldSharingKey {
    FieldSharingKey {
        app_id: "crm".to_owned(),
        module_id: "crm".to_owned(),
        record_type: "customer".to_owned(),
        field_id: field_id.to_owned(),
    }
}

fn policy(field_id: &str, fresh_until: Option<i64>) -> FieldSharingPolicy {
    FieldSharingPolicy {
        pair_id: pair_id(),
        app_id: "crm".to_owned(),
        module_id: "crm".to_owned(),
        record_type: "customer".to_owned(),
        field_id: field_id.to_owned(),
        sharing: SharingDisposition::Shareable,
        purpose: "contact".to_owned(),
        approver_person_id: "person-peer".to_owned(),
        effective_at: 150,
        grant_revision: revision(),
        version: 1,
        field_class: Some(FieldClass::Normal),
        fresh_until,
    }
}

fn grant(field_id: &str, access: FieldAccess) -> FieldAccessGrant {
    FieldAccessGrant {
        key: key(field_id),
        access,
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

async fn save_policies(
    pool: &DatabasePool,
    policies: Vec<FieldSharingPolicy>,
    accesses: Vec<FieldAccessGrant>,
) -> Result<(), FieldSharingError> {
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
            let policies = policies.clone();
            let accesses = accesses.clone();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                repository
                    .save_field_sharing_policies(&policies, &accesses)
                    .await
            })
        })
        .await
}

async fn load_policies(pool: &DatabasePool) -> Vec<FieldSharingPolicy> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<FieldSharingPolicy>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    repository.load_policies("pair-1").await
                })
            },
        )
        .await
        .unwrap()
}

async fn load_accesses(pool: &DatabasePool) -> Vec<FieldAccessGrant> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<FieldAccessGrant>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    repository.load_field_accesses("pair-1").await
                })
            },
        )
        .await
        .unwrap()
}

async fn load_pair(pool: &DatabasePool) -> InstallationPair {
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
        .unwrap()
}

async fn load_tombstones(pool: &DatabasePool) -> Vec<FieldRevocationTombstone> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<FieldRevocationTombstone>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    InstallationPairRepository::load_revocation_tombstones(
                        &mut repository,
                        "pair-1",
                    )
                    .await
                })
            },
        )
        .await
        .unwrap()
}

async fn run_save_pair(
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

fn code_of(error: &FieldSharingError) -> &str {
    match error {
        PgTransactionError::Business(error) => &error.code,
        PgTransactionError::Persistence(_) => "FIELD_SHARING_PERSISTENCE",
    }
}

fn find_policy<'a>(policies: &'a [FieldSharingPolicy], field_id: &str) -> &'a FieldSharingPolicy {
    policies
        .iter()
        .find(|policy| policy.field_id == field_id)
        .unwrap()
}

fn find_access<'a>(accesses: &'a [FieldAccessGrant], field_id: &str) -> &'a FieldAccess {
    &accesses
        .iter()
        .find(|grant| grant.key.field_id == field_id)
        .unwrap()
        .access
}

fn find_app_policy<'a>(
    policies: &'a [FieldSharingPolicy],
    app_id: &str,
    field_id: &str,
) -> &'a FieldSharingPolicy {
    policies
        .iter()
        .find(|row| row.app_id == app_id && row.field_id == field_id)
        .unwrap()
}

fn find_app_access<'a>(
    accesses: &'a [FieldAccessGrant],
    app_id: &str,
    field_id: &str,
) -> &'a FieldAccess {
    &accesses
        .iter()
        .find(|grant| grant.key.app_id == app_id && grant.key.field_id == field_id)
        .unwrap()
        .access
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
        let name = format!("erpx_dev_rust_fielddisp_{token}");
        let lease = format!("erpx-rust-field-sharing-disposition-test:{token}");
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
fn field_disposition_persists_and_gates_after_reload() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;

            let proposed = run_propose(&pool, propose()).await.unwrap();
            assert_eq!(proposed.state, PairState::Proposed);
            let active = run_decide(&pool, decide()).await.unwrap();
            assert_eq!(active.state, PairState::Active);

            let metric_policy = policy("customer.metric", Some(1_000));
            let locked_policy = policy("customer.locked", Some(2_000_000));
            let policies = vec![metric_policy.clone(), locked_policy.clone()];
            let metric_access = FieldAccess {
                disposition: FieldDisposition::Ranged {
                    min: 2_000,
                    max: 3_000,
                },
                can_read: true,
                can_write: true,
                can_export: true,
            };
            let locked_access = FieldAccess {
                disposition: FieldDisposition::Locked,
                can_read: true,
                can_write: true,
                can_export: false,
            };
            let accesses = vec![
                grant("customer.metric", metric_access),
                grant("customer.locked", locked_access),
            ];
            save_policies(&pool, policies.clone(), accesses.clone())
                .await
                .unwrap();

            let loaded_policies = load_policies(&pool).await;
            let mut expected_policies = policies.clone();
            expected_policies.sort_by(|left, right| left.field_id.cmp(&right.field_id));
            assert_eq!(loaded_policies, expected_policies);

            let loaded_accesses = load_accesses(&pool).await;
            assert_eq!(
                loaded_accesses,
                vec![
                    grant("customer.locked", locked_access),
                    grant("customer.metric", metric_access),
                ]
            );

            sqlx::query(
                "INSERT INTO installation_pair_field_sharing(pair_id,app_id,module_id,record_type,\
                 field_id,sharing,purpose,approver_person_id,effective_at,grant_revision,version,\
                 field_class,fresh_until,created_at,updated_at) VALUES \
                 ('pair-1','crm','crm','customer','customer.legacy','shareable','contact',\
                 'person-peer',150,$1,1,NULL,2000000,100,100)",
            )
            .bind(revision())
            .execute(pool.raw())
            .await
            .unwrap();

            let loaded_policies = load_policies(&pool).await;
            let loaded_accesses = load_accesses(&pool).await;
            assert_eq!(
                find_access(&loaded_accesses, "customer.legacy"),
                &FieldAccess::DENY_ALL
            );

            let metric_row = find_policy(&loaded_policies, "customer.metric");
            let metric_rule = find_access(&loaded_accesses, "customer.metric");
            admit_field_write(&active, metric_row, metric_rule, 2_500, &revision(), 200).unwrap();
            assert_eq!(
                admit_field_write(&active, metric_row, metric_rule, 3_500, &revision(), 200)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_VALUE_OUT_OF_RANGE"
            );
            admit_field_read(&active, metric_row, metric_rule, &revision(), 200).unwrap();
            admit_field_export(&active, metric_row, metric_rule, &revision(), 200).unwrap();
            assert_eq!(
                admit_field_write(&active, metric_row, metric_rule, 2_500, &revision(), 1_000)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_POLICY_EXPIRED"
            );
            assert_eq!(
                admit_field_read(&active, metric_row, metric_rule, &revision(), 1_000)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_POLICY_EXPIRED"
            );

            let locked_row = find_policy(&loaded_policies, "customer.locked");
            let locked_rule = find_access(&loaded_accesses, "customer.locked");
            assert_eq!(
                admit_field_write(&active, locked_row, locked_rule, 2_500, &revision(), 200)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_LOCKED"
            );
            admit_field_read(&active, locked_row, locked_rule, &revision(), 200).unwrap();
            assert_eq!(
                admit_field_export(&active, locked_row, locked_rule, &revision(), 200)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_EXPORT_DENIED"
            );

            let legacy_row = find_policy(&loaded_policies, "customer.legacy");
            let legacy_rule = find_access(&loaded_accesses, "customer.legacy");
            assert_eq!(legacy_row.field_class, None);
            assert_eq!(
                admit_field_write(&active, legacy_row, legacy_rule, 2_500, &revision(), 200)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_NOT_SHAREABLE"
            );
            assert_eq!(
                admit_field_read(&active, legacy_row, legacy_rule, &revision(), 200)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_NOT_SHAREABLE"
            );
            assert_eq!(
                admit_field_export(&active, legacy_row, legacy_rule, &revision(), 200)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_NOT_SHAREABLE"
            );
        })
    });
}

#[test]
fn hq_retention_expiry_override_and_post_detach_stale_rejection() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;

            run_propose(&pool, propose()).await.unwrap();
            let active = run_decide(&pool, decide()).await.unwrap();
            assert_eq!(active.state, PairState::Active);

            let metric_access = FieldAccess {
                disposition: FieldDisposition::Ranged {
                    min: 2_000,
                    max: 3_000,
                },
                can_read: true,
                can_write: true,
                can_export: true,
            };
            let contact_access = FieldAccess {
                disposition: FieldDisposition::Ranged {
                    min: 2_000,
                    max: 3_000,
                },
                can_read: true,
                can_write: true,
                can_export: true,
            };
            save_policies(
                &pool,
                vec![
                    policy("customer.metric", Some(1_000)),
                    policy("customer.contact", Some(500_000)),
                ],
                vec![
                    grant("customer.metric", metric_access),
                    grant("customer.contact", contact_access),
                ],
            )
            .await
            .unwrap();

            let loaded = load_policies(&pool).await;
            let loaded_accesses = load_accesses(&pool).await;
            let metric_row = find_policy(&loaded, "customer.metric");
            let metric_rule = find_access(&loaded_accesses, "customer.metric");
            let contact_row = find_policy(&loaded, "customer.contact");
            let contact_rule = find_access(&loaded_accesses, "customer.contact");

            admit_field_read(&active, metric_row, metric_rule, &revision(), 999).unwrap();
            assert_eq!(
                admit_field_read(&active, metric_row, metric_rule, &revision(), 1_000)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_POLICY_EXPIRED"
            );
            assert_eq!(
                admit_field_write(&active, metric_row, metric_rule, 2_500, &revision(), 1_000)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_POLICY_EXPIRED"
            );
            assert_eq!(
                admit_field_export(&active, metric_row, metric_rule, &revision(), 1_000)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_POLICY_EXPIRED"
            );
            admit_field_read(&active, contact_row, contact_rule, &revision(), 1_000).unwrap();
            admit_field_write(&active, contact_row, contact_rule, 2_500, &revision(), 1_000)
                .unwrap();
            admit_field_export(&active, contact_row, contact_rule, &revision(), 1_000).unwrap();
            admit_field_read(&active, contact_row, contact_rule, &revision(), 499_999).unwrap();
            assert_eq!(
                admit_field_read(&active, contact_row, contact_rule, &revision(), 500_000)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_POLICY_EXPIRED"
            );

            let mut metric_v2 = policy("customer.metric", Some(900_000));
            metric_v2.version = 2;
            save_policies(
                &pool,
                vec![metric_v2.clone()],
                vec![grant("customer.metric", metric_access)],
            )
            .await
            .unwrap();

            let overridden = load_policies(&pool).await;
            let overridden_accesses = load_accesses(&pool).await;
            let metric_row = find_policy(&overridden, "customer.metric");
            let metric_rule = find_access(&overridden_accesses, "customer.metric");
            let contact_row = find_policy(&overridden, "customer.contact");
            let contact_rule = find_access(&overridden_accesses, "customer.contact");
            assert_eq!(metric_row.version, 2);
            assert_eq!(metric_row.fresh_until, Some(900_000));
            assert_eq!(contact_row.version, 1);
            assert_eq!(contact_row.fresh_until, Some(500_000));

            admit_field_read(&active, metric_row, metric_rule, &revision(), 1_500).unwrap();
            admit_field_read(&active, metric_row, metric_rule, &revision(), 899_999).unwrap();
            assert_eq!(
                admit_field_read(&active, metric_row, metric_rule, &revision(), 900_000)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_POLICY_EXPIRED"
            );
            assert_eq!(
                admit_field_write(&active, metric_row, metric_rule, 2_500, &revision(), 900_000)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_POLICY_EXPIRED"
            );
            assert_eq!(
                admit_field_read(&active, contact_row, contact_rule, &revision(), 500_000)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_POLICY_EXPIRED"
            );

            let stale = save_policies(
                &pool,
                vec![policy("customer.metric", Some(1_000))],
                vec![grant("customer.metric", metric_access)],
            )
            .await
            .unwrap_err();
            assert_eq!(code_of(&stale), "INSTALLATION_PAIR_REVISION_STALE");

            let cached_metric = find_policy(&load_policies(&pool).await, "customer.metric").clone();
            assert_eq!(cached_metric.version, 2);
            assert_eq!(cached_metric.fresh_until, Some(900_000));

            let detached_rows = sqlx::query(
                "UPDATE installation_pairs SET state='detached',version=version+1,\
                 terminal_at=950000,updated_at=950000 WHERE id='pair-1'",
            )
            .execute(pool.raw())
            .await
            .unwrap()
            .rows_affected();
            assert_eq!(detached_rows, 1);

            let detached = load_pair(&pool).await;
            assert_eq!(detached.state, PairState::Detached);
            assert_eq!(detached.version, 3);

            assert_eq!(
                admit_field_read(&detached, &cached_metric, &metric_access, &revision(), 960_000)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_DETACHED"
            );
            assert_eq!(
                admit_field_write(
                    &detached,
                    &cached_metric,
                    &metric_access,
                    2_500,
                    &revision(),
                    960_000
                )
                .unwrap_err()
                .code,
                "INSTALLATION_PAIR_DETACHED"
            );
            assert_eq!(
                admit_field_export(&detached, &cached_metric, &metric_access, &revision(), 960_000)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_DETACHED"
            );

            let stale_after_detach = save_policies(
                &pool,
                vec![metric_v2],
                vec![grant("customer.metric", metric_access)],
            )
            .await
            .unwrap_err();
            assert_eq!(
                code_of(&stale_after_detach),
                "INSTALLATION_PAIR_REVISION_STALE"
            );

            let mut zombie = detached.clone();
            zombie.state = PairState::Active;
            zombie.version += 1;
            let recovered = run_save_pair(&pool, zombie).await.unwrap_err();
            assert_eq!(code_of(&recovered), "INSTALLATION_PAIR_REVISION_STALE");

            let mut frozen = detached.clone();
            assert_eq!(
                frozen.resume(frozen.version, 960_000).unwrap_err().code,
                "INSTALLATION_PAIR_TERMINAL"
            );

            let reloaded = load_policies(&pool).await;
            let reloaded_accesses = load_accesses(&pool).await;
            let metric_row = find_policy(&reloaded, "customer.metric");
            assert_eq!(metric_row.version, 2);
            assert_eq!(metric_row.fresh_until, Some(900_000));
            assert_eq!(
                find_access(&reloaded_accesses, "customer.metric"),
                &metric_access
            );
            let contact_row = find_policy(&reloaded, "customer.contact");
            assert_eq!(contact_row.version, 1);
            assert_eq!(contact_row.fresh_until, Some(500_000));
            assert_eq!(load_pair(&pool).await.state, PairState::Detached);
        })
    });
}

#[test]
fn revoke_sharing_default_retention_and_field_override_scoped_by_app() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;

            run_propose(&pool, propose()).await.unwrap();
            let active = run_decide(&pool, decide()).await.unwrap();
            assert_eq!(active.state, PairState::Active);

            let crm_policy = policy("customer.metric", Some(900_000));
            let mut sales_policy = policy("customer.metric", Some(900_000));
            sales_policy.app_id = "sales".to_owned();
            sales_policy.module_id = "sales".to_owned();
            let crm_access = FieldAccess {
                disposition: FieldDisposition::Ranged {
                    min: 2_000,
                    max: 3_000,
                },
                can_read: true,
                can_write: true,
                can_export: true,
            };
            let sales_access = FieldAccess {
                disposition: FieldDisposition::Ranged {
                    min: 5_000,
                    max: 6_000,
                },
                can_read: true,
                can_write: true,
                can_export: true,
            };
            save_policies(
                &pool,
                vec![crm_policy.clone(), sales_policy.clone()],
                vec![
                    grant("customer.metric", crm_access),
                    FieldAccessGrant {
                        key: sales_policy.key(),
                        access: sales_access,
                    },
                ],
            )
            .await
            .unwrap();

            sqlx::query(
                "INSERT INTO installation_pair_field_revocations(pair_id,scope,app_id,module_id,\
                 record_type,field_id,grant_revision,field_version,revoked_at,approver_person_id,\
                 reason,retention,evidence_under_hold,created_at,updated_at) VALUES \
                 ('pair-1','field','crm','crm','customer','customer.metric',$1,1,300,\
                 'person-peer','field-revoked','revoke_central_copy',false,300,300)",
            )
            .bind(revision())
            .execute(pool.raw())
            .await
            .unwrap();

            let loaded_policies = load_policies(&pool).await;
            let loaded_accesses = load_accesses(&pool).await;
            let crm_row = find_app_policy(&loaded_policies, "crm", "customer.metric");
            let sales_row = find_app_policy(&loaded_policies, "sales", "customer.metric");
            assert_eq!(crm_row, &crm_policy);
            assert_eq!(sales_row, &sales_policy);
            let crm_rule = find_app_access(&loaded_accesses, "crm", "customer.metric");
            let sales_rule = find_app_access(&loaded_accesses, "sales", "customer.metric");
            assert_eq!(crm_rule, &crm_access);
            assert_eq!(sales_rule, &sales_access);

            let tombstones = load_tombstones(&pool).await;
            assert_eq!(tombstones.len(), 1);
            let field_tombstone = &tombstones[0];
            assert_eq!(
                &field_tombstone.scope,
                &RevocationScope::Field {
                    key: crm_policy.key()
                }
            );
            assert_eq!(
                field_tombstone.retention,
                CentralCopyRetention::RevokeCentralCopy
            );
            assert!(!field_tombstone.evidence_under_hold);
            assert!(field_tombstone.requires_central_copy_removal());
            assert!(field_tombstone.allows_central_copy_removal());
            assert!(field_tombstone.scope_matches(crm_row));
            assert!(field_tombstone.blocks_replay(crm_row));
            assert!(!field_tombstone.scope_matches(sales_row));
            assert!(!field_tombstone.blocks_replay(sales_row));

            assert_eq!(
                require_field_not_revoked(&tombstones, crm_row)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_REVOKED"
            );
            require_field_not_revoked(&tombstones, sales_row).unwrap();

            assert_eq!(
                admit_field_read_with_tombstones(
                    &active,
                    crm_row,
                    &tombstones,
                    crm_rule,
                    &revision(),
                    350
                )
                .unwrap_err()
                .code,
                "FIELD_SHARING_REVOKED"
            );
            assert_eq!(
                admit_field_write_with_tombstones(
                    &active,
                    crm_row,
                    &tombstones,
                    crm_rule,
                    2_500,
                    &revision(),
                    350
                )
                .unwrap_err()
                .code,
                "FIELD_SHARING_REVOKED"
            );
            admit_field_read_with_tombstones(
                &active,
                sales_row,
                &tombstones,
                sales_rule,
                &revision(),
                350,
            )
            .unwrap();
            admit_field_write_with_tombstones(
                &active,
                sales_row,
                &tombstones,
                sales_rule,
                5_500,
                &revision(),
                350,
            )
            .unwrap();

            let mut revoked = load_pair(&pool).await;
            revoked.revoke(revoked.version, 400).unwrap();
            let revoked = run_save_pair(&pool, revoked).await.unwrap();
            assert_eq!(revoked.state, PairState::Revoked);

            let tombstones = load_tombstones(&pool).await;
            assert_eq!(tombstones.len(), 2);
            let pair_tombstone = tombstones
                .iter()
                .find(|row| row.scope == RevocationScope::Pair)
                .unwrap();
            assert_eq!(pair_tombstone.retention, CentralCopyRetention::Retain);
            assert!(pair_tombstone.evidence_under_hold);
            assert!(!pair_tombstone.requires_central_copy_removal());
            assert!(!pair_tombstone.allows_central_copy_removal());
            assert_eq!(pair_tombstone.revoked_at, 400);
            assert_eq!(pair_tombstone.reason, "pair-revoked");

            let loaded_policies = load_policies(&pool).await;
            let loaded_accesses = load_accesses(&pool).await;
            assert_eq!(
                find_app_policy(&loaded_policies, "sales", "customer.metric"),
                &sales_policy
            );
            assert_eq!(
                find_app_access(&loaded_accesses, "sales", "customer.metric"),
                &sales_access
            );
            assert_eq!(
                find_app_policy(&loaded_policies, "crm", "customer.metric"),
                &crm_policy
            );
        })
    });
}
