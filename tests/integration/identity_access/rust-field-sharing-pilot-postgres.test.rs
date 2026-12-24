use erpx_crm_server::public::field_publication::lead_field_publication;
use erpx_identity_access_server::public::field_sharing::{
    CommandIntent, CommandReceipt, DecidePair, FieldClass, FieldRegistration, FieldSharingError,
    FieldSharingKey, FieldSharingPolicy, FreshnessDecision, InstallationId, InstallationPair,
    InstallationPairRepository, PairCommandRepository, PairState, PgFieldSharing, ProjectedField,
    ProposePair, PublicationRegistry, ReceiptOutcome, SharingDisposition, SnapshotFreshness,
    assess_freshness, command_payload_hash, decide_installation_pair, project_publication,
    propose_installation_pair, validate_field_publications, validate_field_sharing_register,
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

fn lead_key(field_id: &str) -> FieldSharingKey {
    FieldSharingKey {
        app_id: "crm".to_owned(),
        module_id: "crm".to_owned(),
        record_type: "lead".to_owned(),
        field_id: field_id.to_owned(),
    }
}

fn pilot_policies() -> Vec<FieldSharingPolicy> {
    let declarations = lead_field_publication();
    validate_field_publications(&declarations).unwrap();
    declarations
        .iter()
        .map(|declaration| {
            let sharing = match declaration.key.field_id.as_str() {
                "lead.contact_detail" => SharingDisposition::ShareableMasked,
                _ => SharingDisposition::Shareable,
            };
            declaration.register(FieldRegistration {
                pair_id: pair_id(),
                sharing,
                purpose: "contact".to_owned(),
                approver_person_id: "person-peer".to_owned(),
                effective_at: 150,
                grant_revision: revision(),
                version: 1,
                fresh_until: Some(2_000_000),
            })
            .unwrap()
        })
        .collect()
}

fn sorted(mut policies: Vec<FieldSharingPolicy>) -> Vec<FieldSharingPolicy> {
    policies.sort_by(|left, right| left.field_id.cmp(&right.field_id));
    policies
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

async fn save_policies(
    pool: &DatabasePool,
    policies: Vec<FieldSharingPolicy>,
) -> Result<(), FieldSharingError> {
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
            let policies = policies.clone();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                repository.save_field_sharing_policies(&policies, &[]).await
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
                    InstallationPairRepository::load_policies(&mut repository, "pair-1").await
                })
            },
        )
        .await
        .unwrap()
}

fn intent() -> CommandIntent {
    let fields = vec![ProjectedField {
        key: lead_key("lead.contact_name"),
        value: 1,
        masked: false,
    }];
    CommandIntent {
        command_id: "cmd-1".to_owned(),
        pair_id: pair_id(),
        company_id: CompanyId::new("company-1").unwrap(),
        package_id: "crm".to_owned(),
        kind: "lead.share".to_owned(),
        purpose: "contact".to_owned(),
        payload_hash: command_payload_hash(&pair_id(), "crm", "lead.share", "contact", &fields)
            .unwrap(),
        grant_revision: revision(),
        prepared_at: 250,
        sent_at: Some(260),
        fields,
        target: None,
    }
}

fn receipt(intent: &CommandIntent, outcome: ReceiptOutcome, checked_at: i64) -> CommandReceipt {
    CommandReceipt {
        command_id: intent.command_id.clone(),
        pair_id: intent.pair_id.clone(),
        package_id: intent.package_id.clone(),
        kind: intent.kind.clone(),
        payload_hash: intent.payload_hash.clone(),
        outcome,
        reason: None,
        recorded_at: 270,
        checked_at,
    }
}

async fn save_intent(pool: &DatabasePool, intent: CommandIntent) -> Result<(), FieldSharingError> {
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
            let intent = intent.clone();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                repository.save_command_intent(&intent).await
            })
        })
        .await
}

async fn save_receipt(
    pool: &DatabasePool,
    value: CommandReceipt,
) -> Result<(), FieldSharingError> {
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
            let value = value.clone();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                repository.save_command_receipt(&value).await
            })
        })
        .await
}

async fn load_receipt(pool: &DatabasePool) -> Option<CommandReceipt> {
    PgUnitOfWork::new(pool.clone())
        .run::<Option<CommandReceipt>, BusinessError, _>(
            TransactionOptions::default(),
            |connection| {
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    repository.load_command_receipt("cmd-1").await
                })
            },
        )
        .await
        .unwrap()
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

fn assert_registry(registry: &PublicationRegistry) {
    registry.validate().unwrap();
    assert_eq!(registry.fields.len(), 3);
    assert_eq!(registry.fields[0].key, lead_key("lead.brief"));
    assert_eq!(registry.fields[0].sharing, SharingDisposition::Shareable);
    assert_eq!(registry.fields[0].kind, FieldClass::Private);
    assert_eq!(registry.fields[0].purpose, "contact");
    assert_eq!(registry.fields[0].effective_at, 150);
    assert_eq!(registry.fields[1].key, lead_key("lead.contact_detail"));
    assert_eq!(
        registry.fields[1].sharing,
        SharingDisposition::ShareableMasked
    );
    assert_eq!(registry.fields[1].kind, FieldClass::Normal);
    assert_eq!(registry.fields[1].purpose, "contact");
    assert_eq!(registry.fields[1].effective_at, 150);
    assert_eq!(registry.fields[2].key, lead_key("lead.contact_name"));
    assert_eq!(registry.fields[2].sharing, SharingDisposition::Shareable);
    assert_eq!(registry.fields[2].kind, FieldClass::Normal);
    assert_eq!(registry.fields[2].purpose, "contact");
    assert_eq!(registry.fields[2].effective_at, 150);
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
        let name = format!("erpx_dev_rust_fieldpilot_{token}");
        let lease = format!("erpx-rust-field-sharing-pilot-test:{token}");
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
fn crm_pilot_register_round_trip_and_projection() {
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

            let policies = pilot_policies();
            validate_field_sharing_register(&policies).unwrap();
            save_policies(&pool, policies.clone()).await.unwrap();
            assert_eq!(load_policies(&pool).await, sorted(policies.clone()));

            let freshness = SnapshotFreshness {
                source_installation_id: InstallationId::new("install-a").unwrap(),
                version: 1,
                captured_at: 150,
                fresh_until: 1_000_000,
                digest: "c".repeat(64),
            };
            let registry = load_registry(&pool, active.clone(), freshness).await;
            assert_registry(&registry);
            assert_eq!(registry.freshness.fresh_until, 1_000_000);

            let projected = project_publication(
                &active,
                &registry,
                "contact",
                200,
                &[
                    (lead_key("lead.contact_name"), "Ada".to_owned()),
                    (
                        lead_key("lead.contact_detail"),
                        "ada@example.test".to_owned(),
                    ),
                    (lead_key("lead.brief"), "internal notes".to_owned()),
                    (lead_key("lead.title"), "Quarterly deal".to_owned()),
                ],
            )
            .unwrap();
            assert_eq!(projected.len(), 2);
            assert_eq!(projected[0].key, lead_key("lead.contact_name"));
            assert_eq!(projected[0].value, "Ada");
            assert!(!projected[0].masked);
            assert_eq!(projected[1].key, lead_key("lead.contact_detail"));
            assert_eq!(projected[1].value, "ada@example.test");
            assert!(projected[1].masked);
            assert!(projected
                .iter()
                .all(|field| field.key != lead_key("lead.brief")
                    && field.key != lead_key("lead.title")
                    && field.value != "internal notes"
                    && field.value != "Quarterly deal"));
            let denied = project_publication(
                &active,
                &registry,
                "contact",
                200,
                &[
                    (lead_key("lead.brief"), "internal notes".to_owned()),
                    (lead_key("lead.title"), "Quarterly deal".to_owned()),
                ],
            )
            .unwrap();
            assert!(denied.is_empty());

            let mut revised = policies.clone();
            for policy in &mut revised {
                policy.version = 2;
                if policy.field_id == "lead.contact_detail" {
                    policy.fresh_until = Some(3_000_000);
                }
            }
            save_policies(&pool, revised.clone()).await.unwrap();
            assert_eq!(load_policies(&pool).await, sorted(revised));

            let error = save_policies(&pool, policies).await.unwrap_err();
            assert_eq!(business_code(&error), "INSTALLATION_PAIR_REVISION_STALE");
            let current = load_policies(&pool).await;
            assert!(current.iter().all(|policy| policy.version == 2));
        })
    });
}

fn snapshot(version: i64, captured_at: i64, fresh_until: i64, digest: String) -> SnapshotFreshness {
    SnapshotFreshness {
        source_installation_id: InstallationId::new("install-a").unwrap(),
        version,
        captured_at,
        fresh_until,
        digest,
    }
}

#[test]
fn offline_receipt_outdated_policy_on_reconnect_preserves_lawful_original() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            run_propose(&pool, propose()).await.unwrap();
            let active = run_decide(&pool, decide()).await.unwrap();
            let policies = pilot_policies();
            save_policies(&pool, policies.clone()).await.unwrap();
            assert_eq!(load_policies(&pool).await, sorted(policies.clone()));

            let fields: Vec<(FieldSharingKey, String)> = vec![
                (lead_key("lead.contact_name"), "Ada".to_owned()),
                (
                    lead_key("lead.contact_detail"),
                    "ada@example.test".to_owned(),
                ),
            ];
            let receipt = snapshot(1, 150, 500, "c".repeat(64));
            let offline = load_registry(&pool, active.clone(), receipt.clone()).await;
            assert_registry(&offline);
            assert_eq!(offline.freshness.fresh_until, 500);
            assert_eq!(
                assess_freshness(&active, None, &receipt, 200).unwrap(),
                FreshnessDecision::Accept
            );
            let projected = project_publication(&active, &offline, "contact", 200, &fields)
                .unwrap();
            assert_eq!(projected.len(), 2);
            assert_eq!(projected[0].value, "Ada");
            assert!(projected[1].masked);

            let mut revised = policies.clone();
            for policy in &mut revised {
                policy.version = 2;
                if policy.field_id == "lead.contact_detail" {
                    policy.fresh_until = Some(3_000_000);
                }
            }
            save_policies(&pool, revised.clone()).await.unwrap();
            let current_snapshot = snapshot(2, 300, 4_000_000, "d".repeat(64));
            let current = load_registry(&pool, active.clone(), current_snapshot).await;
            assert_registry(&current);
            assert_eq!(current.freshness.fresh_until, 2_000_000);

            let regressed = assess_freshness(&active, Some(&current.freshness), &receipt, 400)
                .unwrap_err();
            assert_eq!(regressed.code, "SNAPSHOT_REGRESSED");
            let conflict_snapshot = snapshot(2, 300, 4_000_000, "e".repeat(64));
            let conflict =
                assess_freshness(&active, Some(&current.freshness), &conflict_snapshot, 400)
                    .unwrap_err();
            assert_eq!(conflict.code, "SNAPSHOT_CONFLICT");
            assert_eq!(
                assess_freshness(
                    &active,
                    Some(&current.freshness),
                    &current.freshness.clone(),
                    400
                )
                .unwrap(),
                FreshnessDecision::AcceptDuplicate
            );
            let stale = project_publication(&active, &offline, "contact", 600, &fields)
                .unwrap_err();
            assert_eq!(stale.code, "SNAPSHOT_STALE");

            assert_eq!(load_policies(&pool).await, sorted(revised.clone()));
            assert_eq!(reread_pair(&pool).await, Some(active.clone()));
            let error = save_policies(&pool, policies).await.unwrap_err();
            assert_eq!(business_code(&error), "INSTALLATION_PAIR_REVISION_STALE");
            assert_eq!(load_policies(&pool).await, sorted(revised));

            let lawful = project_publication(&active, &current, "contact", 400, &fields).unwrap();
            assert_eq!(lawful.len(), 2);
            assert_eq!(lawful[0].value, "Ada");
            assert!(!lawful[0].masked);
            assert_eq!(lawful[1].value, "ada@example.test");
            assert!(lawful[1].masked);
        })
    });
}

#[test]
fn stale_receipt_refresh_never_overwrites_accepted_outcome() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            run_propose(&pool, propose()).await.unwrap();
            run_decide(&pool, decide()).await.unwrap();
            save_policies(&pool, pilot_policies()).await.unwrap();

            let intent = intent();
            save_intent(&pool, intent.clone()).await.unwrap();

            let accepted = receipt(&intent, ReceiptOutcome::Confirmed, 270);
            save_receipt(&pool, accepted.clone()).await.unwrap();
            assert_eq!(load_receipt(&pool).await, Some(accepted.clone()));

            let mut refreshed = accepted.clone();
            refreshed.checked_at = 300;
            save_receipt(&pool, refreshed.clone()).await.unwrap();
            assert_eq!(load_receipt(&pool).await, Some(refreshed.clone()));

            let mut stale = accepted.clone();
            stale.checked_at = 280;
            save_receipt(&pool, stale).await.unwrap();
            assert_eq!(load_receipt(&pool).await, Some(refreshed.clone()));

            let racing = receipt(&intent, ReceiptOutcome::Denied, 400);
            let error = save_receipt(&pool, racing).await.unwrap_err();
            assert_eq!(business_code(&error), "PAIR_COMMAND_CONFLICT");
            assert_eq!(load_receipt(&pool).await, Some(refreshed));
        })
    });
}
