use erpx_identity_access_server::public::field_sharing::{
    AppGrantBatch, AppGrantChange, CentralCopyRetention, CommandCallerBinding, CommandEnvelope,
    CommandInput, CommandIntent, CommandReceipt, CommandStatus, CommandTransportOutcome,
    DecidePair, FieldAccess, FieldAccessGrant, FieldClass, FieldDisposition,
    FieldRevocationTombstone, FieldSharingError, FieldSharingKey, FieldSharingPolicy,
    InstallationId, InstallationPair, PairAppGrant, PairCommandRepository, PairCommandTransport,
    PairDirection, PairFuture, PairState, PgFieldSharing, ProjectedField,
    ProposePair, QueuedReplayReport,
    QueuedReplayTrigger, ReceiptOutcome, RestoreBarrierRepository, RevocationScope,
    SharingDisposition, TransportReply, apply_pair_app_grant_batch, command_payload_hash,
    decide_installation_pair, drain_pair_command_queue, pair_app_grant_revision,
    prepare_and_send_pair_command, propose_installation_pair, verify_pair_command,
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
        module: "pos".to_owned(),
        roles: Vec::new(),
        conditions: Vec::new(),
        risk: "normal".to_owned(),
        availability: PermissionAvailability::Live,
        edition: PermissionEdition::Community,
        namespace: PermissionNamespace::Customer,
        permitted_scopes: None,
        identity_based: false,
    };
    PermissionCatalog::new(vec![permission("pos.sell")]).unwrap()
}

fn business_code(error: &FieldSharingError) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(error) => panic!("unexpected persistence failure: {error}"),
    }
}

fn cmd_key(field_id: &str) -> FieldSharingKey {
    FieldSharingKey {
        app_id: "pos".to_owned(),
        module_id: "pos".to_owned(),
        record_type: "room_charge".to_owned(),
        field_id: field_id.to_owned(),
    }
}

fn policy(field_id: &str) -> FieldSharingPolicy {
    FieldSharingPolicy {
        pair_id: pair_id(),
        app_id: "pos".to_owned(),
        module_id: "pos".to_owned(),
        record_type: "room_charge".to_owned(),
        field_id: field_id.to_owned(),
        sharing: SharingDisposition::Shareable,
        purpose: "charge".to_owned(),
        approver_person_id: "person-peer".to_owned(),
        effective_at: 150,
        grant_revision: revision(),
        version: 1,
        field_class: Some(FieldClass::Normal),
        fresh_until: Some(2_000_000),
    }
}

fn accesses() -> Vec<FieldAccessGrant> {
    vec![
        FieldAccessGrant {
            key: cmd_key("room_charge.amount"),
            access: FieldAccess {
                disposition: FieldDisposition::Ranged {
                    min: 0,
                    max: 100_000,
                },
                can_read: true,
                can_write: true,
                can_export: true,
            },
        },
        FieldAccessGrant {
            key: cmd_key("room_charge.locked"),
            access: FieldAccess {
                disposition: FieldDisposition::Locked,
                can_read: true,
                can_write: true,
                can_export: true,
            },
        },
    ]
}

fn cmd_input(command_id: &str, field_id: &str, amount: i64) -> CommandInput {
    CommandInput {
        command_id: command_id.to_owned(),
        pair_id: pair_id(),
        package_id: "pos".to_owned(),
        kind: "charge_to_room".to_owned(),
        purpose: "charge".to_owned(),
        fields: vec![(cmd_key(field_id), amount)],
        target: None,
    }
}

fn cmd_fields(field_id: &str, amount: i64) -> Vec<ProjectedField<i64>> {
    vec![ProjectedField {
        key: cmd_key(field_id),
        value: amount,
        masked: false,
    }]
}

fn expected_intent(
    command_id: &str,
    amount: i64,
    prepared_at: i64,
    sent_at: Option<i64>,
) -> CommandIntent {
    let fields = cmd_fields("room_charge.amount", amount);
    CommandIntent {
        command_id: command_id.to_owned(),
        pair_id: pair_id(),
        company_id: CompanyId::new("company-1").unwrap(),
        package_id: "pos".to_owned(),
        kind: "charge_to_room".to_owned(),
        purpose: "charge".to_owned(),
        payload_hash: command_payload_hash(&pair_id(), "pos", "charge_to_room", "charge", &fields)
            .unwrap(),
        grant_revision: revision(),
        prepared_at,
        sent_at,
        fields,
        target: None,
    }
}

#[derive(Default)]
struct FakeTransport {
    sent: Vec<CommandEnvelope>,
    dest: Vec<CommandReceipt>,
    lookups: usize,
    lose_receipt: bool,
}

impl FakeTransport {
    fn record(&mut self, envelope: &CommandEnvelope) -> CommandReceipt {
        let receipt = CommandReceipt {
            command_id: envelope.command_id.clone(),
            pair_id: envelope.pair_id.clone(),
            package_id: envelope.package_id.clone(),
            kind: envelope.kind.clone(),
            payload_hash: envelope.payload_hash.clone(),
            outcome: ReceiptOutcome::Confirmed,
            reason: None,
            recorded_at: envelope.prepared_at + 50,
            checked_at: envelope.prepared_at + 50,
        };
        self.dest.push(receipt.clone());
        receipt
    }
}

impl PairCommandTransport for FakeTransport {
    type Error = FieldSharingError;

    fn send<'a>(
        &'a mut self,
        envelope: &'a CommandEnvelope,
    ) -> PairFuture<'a, TransportReply, Self::Error> {
        Box::pin(async move {
            self.sent.push(envelope.clone());
            if let Some(existing) = self
                .dest
                .iter()
                .find(|row| row.command_id == envelope.command_id)
            {
                return Ok(TransportReply::Receipt(existing.clone()));
            }
            let receipt = self.record(envelope);
            if self.lose_receipt {
                Ok(TransportReply::Unknown)
            } else {
                Ok(TransportReply::Receipt(receipt))
            }
        })
    }

    fn lookup_receipt<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
        Box::pin(async move {
            self.lookups += 1;
            Ok(self
                .dest
                .iter()
                .find(|row| row.command_id == command_id)
                .cloned())
        })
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

async fn seed_grant(pool: &DatabasePool) {
    let empty = pair_app_grant_revision(&pair_id(), &[]).unwrap();
    let batch = AppGrantBatch {
        pair_id: pair_id(),
        expected_revision: empty,
        changes: vec![AppGrantChange::Upsert {
            package_id: "pos".to_owned(),
            directions: vec![PairDirection::Transact],
            permission_ids: vec!["pos.sell".to_owned()],
            expected_version: 0,
        }],
        idempotency_key: "cmd-grant-key-0001".to_owned(),
    };
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let batch = batch.clone();
            Box::pin(async move {
                let catalog = catalog();
                let mut repository = PgFieldSharing::new(connection);
                apply_pair_app_grant_batch(&mut repository, &catalog, &batch, 300).await
            })
        })
        .await
        .unwrap();
}

async fn seed_policies(pool: &DatabasePool) {
    let policies = vec![policy("room_charge.amount"), policy("room_charge.locked")];
    let grants = accesses();
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
            let policies = policies.clone();
            let grants = grants.clone();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                repository
                    .save_field_sharing_policies(&policies, &grants)
                    .await
            })
        })
        .await
        .unwrap();
}

async fn run_prepare(
    pool: &DatabasePool,
    transport: &mut FakeTransport,
    input: CommandInput,
    now: i64,
) -> Result<CommandTransportOutcome, FieldSharingError> {
    PgUnitOfWork::new(pool.clone())
        .run_with_context::<CommandTransportOutcome, BusinessError, FakeTransport, _>(
            TransactionOptions::default(),
            transport,
            move |connection, transport| {
                let input = input.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    prepare_and_send_pair_command(&mut repository, transport, &input, now).await
                })
            },
        )
        .await
}

async fn run_verify(
    pool: &DatabasePool,
    transport: &mut FakeTransport,
    command_id: &str,
    now: i64,
) -> Result<CommandTransportOutcome, FieldSharingError> {
    let command_id = command_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run_with_context::<CommandTransportOutcome, BusinessError, FakeTransport, _>(
            TransactionOptions::default(),
            transport,
            move |connection, transport| {
                let command_id = command_id.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    verify_pair_command(&mut repository, transport, &command_id, now).await
                })
            },
        )
        .await
}

async fn load_intent(pool: &DatabasePool, command_id: &str) -> Option<CommandIntent> {
    let command_id = command_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Option<CommandIntent>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let command_id = command_id.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    repository.load_command_intent(&command_id).await
                })
            },
        )
        .await
        .unwrap()
}

async fn load_receipt(pool: &DatabasePool, command_id: &str) -> Option<CommandReceipt> {
    let command_id = command_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Option<CommandReceipt>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let command_id = command_id.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    repository.load_command_receipt(&command_id).await
                })
            },
        )
        .await
        .unwrap()
}

async fn save_intent(pool: &DatabasePool, intent: CommandIntent) {
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
            let intent = intent.clone();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                repository.save_command_intent(&intent).await
            })
        })
        .await
        .unwrap();
}

fn binding(command_id: &str, submitted_at: i64) -> CommandCallerBinding {
    CommandCallerBinding {
        command_id: command_id.to_owned(),
        pair_id: pair_id(),
        company_id: CompanyId::new("company-1").unwrap(),
        holding_id: HoldingId::new("holding-1").unwrap(),
        branch_id: RecordId::new("branch-1").unwrap(),
        user_id: UserId::new("user-original").unwrap(),
        submitted_at,
    }
}

async fn save_binding(pool: &DatabasePool, value: CommandCallerBinding) {
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
            let value = value.clone();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                repository.save_command_caller_binding(&value).await
            })
        })
        .await
        .unwrap();
}

async fn run_drain(
    pool: &DatabasePool,
    transport: &mut FakeTransport,
    now: i64,
) -> Result<QueuedReplayReport, FieldSharingError> {
    PgUnitOfWork::new(pool.clone())
        .run_with_context::<QueuedReplayReport, BusinessError, FakeTransport, _>(
            TransactionOptions::default(),
            transport,
            move |connection, transport| {
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    drain_pair_command_queue(
                        &mut repository,
                        transport,
                        "pair-1",
                        QueuedReplayTrigger::NetworkRecovered,
                        now,
                    )
                    .await
                })
            },
        )
        .await
}

async fn load_tombstones(pool: &DatabasePool) -> Vec<FieldRevocationTombstone> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<FieldRevocationTombstone>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    repository.load_revocation_tombstones("pair-1").await
                })
            },
        )
        .await
        .unwrap()
}

async fn revoke_amount_field(pool: &DatabasePool) {
    let tombstone = FieldRevocationTombstone::for_field(
        &policy("room_charge.amount"),
        "person-peer",
        "withdrawn",
        300,
        CentralCopyRetention::RevokeCentralCopy,
        false,
    )
    .unwrap();
    PgUnitOfWork::new(pool.clone())
        .run::<FieldRevocationTombstone, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let tombstone = tombstone.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    RestoreBarrierRepository::record_tombstone(&mut repository, &tombstone).await
                })
            },
        )
        .await
        .unwrap();
}

async fn save_successor(pool: &DatabasePool, version: i64, effective_at: i64) {
    let mut successor = policy("room_charge.amount");
    successor.version = version;
    successor.effective_at = effective_at;
    let policies = vec![successor];
    let grants = vec![accesses()[0].clone()];
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
            let policies = policies.clone();
            let grants = grants.clone();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                repository
                    .save_field_sharing_policies(&policies, &grants)
                    .await
            })
        })
        .await
        .unwrap();
}

async fn count_arg(pool: &DatabasePool, sql: &'static str, arg: &str) -> i64 {
    sqlx::query_scalar(sql)
        .bind(arg)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn count_all(pool: &DatabasePool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(pool.raw())
        .await
        .unwrap()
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
        let name = format!("erpx_dev_rust_fieldcmd_{token}");
        let lease = format!("erpx-rust-field-sharing-command-test:{token}");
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
fn pair_command_persists_intent_and_receipt_across_restarts() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;

            let proposed = run_propose(&pool, propose()).await.unwrap();
            assert_eq!(proposed.state, PairState::Proposed);
            let active = run_decide(&pool, decide()).await.unwrap();
            assert_eq!(active.state, PairState::Active);

            seed_grant(&pool).await;
            seed_policies(&pool).await;

            let mut transport = FakeTransport::default();
            let first = run_prepare(
                &pool,
                &mut transport,
                cmd_input("cmd-0001", "room_charge.amount", 1500),
                200,
            )
            .await
            .unwrap();
            assert_eq!(first.status, CommandStatus::Confirmed);
            assert_eq!(transport.sent.len(), 1);
            assert_eq!(
                transport.sent[0].fields,
                cmd_fields("room_charge.amount", 1500)
            );
            assert_eq!(transport.sent[0].payload_hash, first.payload_hash);

            let expected_first = expected_intent("cmd-0001", 1500, 200, Some(200));
            assert_eq!(first.payload_hash, expected_first.payload_hash);
            assert_eq!(
                load_intent(&pool, "cmd-0001").await,
                Some(expected_first.clone())
            );
            let first_receipt = load_receipt(&pool, "cmd-0001").await.unwrap();
            assert_eq!(first_receipt.outcome, ReceiptOutcome::Confirmed);
            assert_eq!(first_receipt.payload_hash, expected_first.payload_hash);
            assert_eq!(first_receipt.pair_id, pair_id());
            assert_eq!(first_receipt.package_id, "pos");
            assert_eq!(first_receipt.kind, "charge_to_room");
            assert_eq!(first_receipt.recorded_at, 250);
            assert_eq!(first_receipt.checked_at, 250);

            let mut restamped = expected_first.clone();
            restamped.sent_at = Some(999);
            save_intent(&pool, restamped).await;
            assert_eq!(
                load_intent(&pool, "cmd-0001").await,
                Some(expected_first.clone())
            );

            let duplicate = run_prepare(
                &pool,
                &mut transport,
                cmd_input("cmd-0001", "room_charge.amount", 1500),
                300,
            )
            .await
            .unwrap();
            assert_eq!(duplicate.status, CommandStatus::Confirmed);
            assert_eq!(duplicate.payload_hash, first.payload_hash);
            assert_eq!(transport.sent.len(), 1);
            assert_eq!(
                load_intent(&pool, "cmd-0001").await,
                Some(expected_first.clone())
            );

            let conflicted = run_prepare(
                &pool,
                &mut transport,
                cmd_input("cmd-0001", "room_charge.amount", 1400),
                400,
            )
            .await
            .unwrap();
            assert_eq!(conflicted.status, CommandStatus::Conflicted);
            assert_eq!(conflicted.payload_hash, first.payload_hash);
            assert_eq!(
                conflicted.receipt.as_ref().unwrap().payload_hash,
                first.payload_hash
            );
            assert_eq!(transport.sent.len(), 1);
            assert_eq!(transport.dest.len(), 1);
            assert_eq!(
                load_intent(&pool, "cmd-0001").await,
                Some(expected_first.clone())
            );
            assert_eq!(
                load_receipt(&pool, "cmd-0001").await.unwrap().outcome,
                ReceiptOutcome::Confirmed
            );

            let locked_error = run_prepare(
                &pool,
                &mut transport,
                cmd_input("cmd-0002", "room_charge.locked", 1500),
                500,
            )
            .await
            .unwrap_err();
            assert_eq!(business_code(&locked_error), "FIELD_SHARING_LOCKED");
            assert_eq!(transport.sent.len(), 1);
            assert_eq!(load_intent(&pool, "cmd-0002").await, None);
            let locked_count = sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1",
            )
            .bind("cmd-0002")
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(locked_count, 0);

            transport.lose_receipt = true;
            let awaiting = run_prepare(
                &pool,
                &mut transport,
                cmd_input("cmd-0003", "room_charge.amount", 1600),
                600,
            )
            .await
            .unwrap();
            assert_eq!(awaiting.status, CommandStatus::AwaitingOutcome);
            assert!(awaiting.receipt.is_none());
            assert_eq!(transport.sent.len(), 2);
            assert_eq!(
                load_intent(&pool, "cmd-0003").await,
                Some(expected_intent("cmd-0003", 1600, 600, Some(600)))
            );
            assert_eq!(load_receipt(&pool, "cmd-0003").await, None);

            transport.lose_receipt = false;
            let lookups_before = transport.lookups;
            let verified = run_verify(&pool, &mut transport, "cmd-0003", 700)
                .await
                .unwrap();
            assert_eq!(verified.status, CommandStatus::Confirmed);
            assert_eq!(transport.sent.len(), 2);
            assert_eq!(transport.lookups, lookups_before + 1);
            assert_eq!(transport.dest.len(), 2);
            let verified_receipt = load_receipt(&pool, "cmd-0003").await.unwrap();
            assert_eq!(verified_receipt.outcome, ReceiptOutcome::Confirmed);
            assert_eq!(verified_receipt.payload_hash, awaiting.payload_hash);
            assert_eq!(verified_receipt.recorded_at, 650);
            assert_eq!(verified_receipt.checked_at, 700);

            let reverified = run_verify(&pool, &mut transport, "cmd-0003", 800)
                .await
                .unwrap();
            assert_eq!(reverified.status, CommandStatus::Confirmed);
            assert_eq!(transport.sent.len(), 2);
            assert_eq!(transport.lookups, lookups_before + 1);

            let stored = run_verify(&pool, &mut transport, "cmd-0001", 900)
                .await
                .unwrap();
            assert_eq!(stored.status, CommandStatus::Confirmed);
            assert_eq!(stored.payload_hash, first.payload_hash);
            assert_eq!(transport.sent.len(), 2);
            assert_eq!(transport.lookups, lookups_before + 1);
        })
    });
}

#[test]
fn field_revocation_holds_stale_queue_and_receipt_replay() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            run_propose(&pool, propose()).await.unwrap();
            assert_eq!(
                run_decide(&pool, decide()).await.unwrap().state,
                PairState::Active
            );
            seed_grant(&pool).await;
            seed_policies(&pool).await;

            let mut t_ok = FakeTransport::default();
            let confirmed = run_prepare(
                &pool,
                &mut t_ok,
                cmd_input("cmd-rv-ok", "room_charge.amount", 1500),
                200,
            )
            .await
            .unwrap();
            assert_eq!(confirmed.status, CommandStatus::Confirmed);

            let mut t_lost = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let lost = run_prepare(
                &pool,
                &mut t_lost,
                cmd_input("cmd-rv-lost", "room_charge.amount", 1500),
                210,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome);
            let lost_receipt = t_lost.dest[0].clone();
            save_binding(&pool, binding("cmd-rv-lost", 180)).await;

            let mut t_lost2 = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let lost2 = run_prepare(
                &pool,
                &mut t_lost2,
                cmd_input("cmd-rv-lost2", "room_charge.amount", 1500),
                220,
            )
            .await
            .unwrap();
            assert_eq!(lost2.status, CommandStatus::AwaitingOutcome);
            save_binding(&pool, binding("cmd-rv-lost2", 190)).await;

            revoke_amount_field(&pool).await;
            let tombstones = load_tombstones(&pool).await;
            assert_eq!(tombstones.len(), 1);
            assert_eq!(
                tombstones[0].scope,
                RevocationScope::Field {
                    key: cmd_key("room_charge.amount")
                }
            );
            assert_eq!(tombstones[0].field_version, Some(1));
            assert_eq!(tombstones[0].revoked_at, 300);
            assert_eq!(tombstones[0].approver_person_id, "person-peer");

            let mut t_drain = FakeTransport::default();
            let report = run_drain(&pool, &mut t_drain, 400).await.unwrap();
            assert_eq!(report.outcomes.len(), 2);
            assert_eq!(report.outcomes[0].command_id, "cmd-rv-lost");
            assert_eq!(report.outcomes[1].command_id, "cmd-rv-lost2");
            for outcome in &report.outcomes {
                assert_eq!(outcome.status, CommandStatus::AwaitingOutcome);
                assert_eq!(outcome.held.as_deref(), Some("FIELD_SHARING_REVOKED"));
                assert!(!outcome.resent);
                assert!(outcome.receipt.is_none());
            }
            assert_eq!(t_drain.sent.len(), 0);
            assert_eq!(t_drain.lookups, 2);
            assert_eq!(load_receipt(&pool, "cmd-rv-lost").await, None);
            assert_eq!(load_receipt(&pool, "cmd-rv-lost2").await, None);

            let mut t_verify = FakeTransport::default();
            let verified = run_verify(&pool, &mut t_verify, "cmd-rv-ok", 410)
                .await
                .unwrap();
            assert_eq!(verified.status, CommandStatus::Confirmed);
            assert_eq!(verified.held.as_deref(), Some("FIELD_SHARING_REVOKED"));
            assert!(verified.receipt.is_some());
            assert_eq!(t_verify.sent.len(), 0);
            assert_eq!(t_verify.lookups, 0);

            let mut t_replay = FakeTransport::default();
            let replayed = run_prepare(
                &pool,
                &mut t_replay,
                cmd_input("cmd-rv-ok", "room_charge.amount", 1500),
                420,
            )
            .await
            .unwrap();
            assert_eq!(replayed.status, CommandStatus::Confirmed);
            assert_eq!(replayed.payload_hash, confirmed.payload_hash);
            assert_eq!(replayed.held.as_deref(), Some("FIELD_SHARING_REVOKED"));
            assert_eq!(t_replay.sent.len(), 0);

            let mut t_new = FakeTransport::default();
            let denied = run_prepare(
                &pool,
                &mut t_new,
                cmd_input("cmd-rv-new", "room_charge.amount", 1500),
                430,
            )
            .await
            .unwrap_err();
            assert_eq!(business_code(&denied), "FIELD_SHARING_REVOKED");
            assert_eq!(t_new.sent.len(), 0);
            assert_eq!(load_intent(&pool, "cmd-rv-new").await, None);
            assert_eq!(
                count_arg(
                    &pool,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                3
            );
            assert_eq!(
                count_all(&pool, "SELECT count(*) FROM installation_pair_command_receipts").await,
                1
            );

            let mut t_peer = FakeTransport::default();
            t_peer.dest.push(lost_receipt);
            let late = run_verify(&pool, &mut t_peer, "cmd-rv-lost", 440)
                .await
                .unwrap();
            assert_eq!(late.status, CommandStatus::Confirmed);
            assert_eq!(late.held.as_deref(), Some("FIELD_SHARING_REVOKED"));
            assert_eq!(t_peer.sent.len(), 0);
            assert_eq!(t_peer.lookups, 1);
            let stored_late = load_receipt(&pool, "cmd-rv-lost").await.unwrap();
            assert_eq!(stored_late.outcome, ReceiptOutcome::Confirmed);
            assert_eq!(stored_late.checked_at, 440);
            assert_eq!(stored_late.payload_hash, lost.payload_hash);

            save_successor(&pool, 2, 300).await;
            let mut t_equal = FakeTransport::default();
            let held_report = run_drain(&pool, &mut t_equal, 460).await.unwrap();
            assert_eq!(held_report.outcomes.len(), 1);
            assert_eq!(held_report.outcomes[0].command_id, "cmd-rv-lost2");
            assert_eq!(held_report.outcomes[0].status, CommandStatus::AwaitingOutcome);
            assert_eq!(
                held_report.outcomes[0].held.as_deref(),
                Some("FIELD_SHARING_REVOKED")
            );
            assert!(!held_report.outcomes[0].resent);
            assert_eq!(t_equal.sent.len(), 0);
            assert_eq!(load_receipt(&pool, "cmd-rv-lost2").await, None);

            save_successor(&pool, 3, 400).await;
            let mut t_released = FakeTransport::default();
            let released = run_drain(&pool, &mut t_released, 470).await.unwrap();
            assert_eq!(released.outcomes.len(), 1);
            assert_eq!(released.outcomes[0].command_id, "cmd-rv-lost2");
            assert_eq!(released.outcomes[0].held, None);
            assert!(released.outcomes[0].resent);
            assert_eq!(released.outcomes[0].status, CommandStatus::Confirmed);
            assert_eq!(t_released.sent.len(), 1);
            assert!(load_receipt(&pool, "cmd-rv-lost2").await.is_some());

            assert_eq!(
                count_all(&pool, "SELECT count(*) FROM installation_pair_commands").await,
                3
            );
            assert_eq!(
                count_all(&pool, "SELECT count(*) FROM installation_pair_command_receipts").await,
                3
            );
            assert_eq!(
                count_arg(
                    &pool,
                    "SELECT count(*) FROM installation_pair_field_revocations WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                1
            );
        })
    });
}

#[test]
fn persisted_peer_dedup_after_reconnect() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            run_propose(&pool, propose()).await.unwrap();
            assert_eq!(
                run_decide(&pool, decide()).await.unwrap().state,
                PairState::Active
            );
            seed_grant(&pool).await;
            seed_policies(&pool).await;

            let mut t_lost = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let awaiting = run_prepare(
                &pool,
                &mut t_lost,
                cmd_input("cmd-reconnect", "room_charge.amount", 1500),
                200,
            )
            .await
            .unwrap();
            assert_eq!(awaiting.status, CommandStatus::AwaitingOutcome);
            assert!(awaiting.receipt.is_none());
            assert_eq!(t_lost.sent.len(), 1);
            assert_eq!(t_lost.dest.len(), 1);
            let peer_receipt = t_lost.dest[0].clone();
            assert_eq!(peer_receipt.outcome, ReceiptOutcome::Confirmed);
            assert_eq!(peer_receipt.recorded_at, 250);
            assert_eq!(
                load_intent(&pool, "cmd-reconnect").await,
                Some(expected_intent("cmd-reconnect", 1500, 200, Some(200)))
            );
            assert_eq!(load_receipt(&pool, "cmd-reconnect").await, None);
            save_binding(&pool, binding("cmd-reconnect", 190)).await;

            let mut t_re = FakeTransport {
                dest: vec![peer_receipt.clone()],
                ..Default::default()
            };
            let dup = run_prepare(
                &pool,
                &mut t_re,
                cmd_input("cmd-reconnect", "room_charge.amount", 1500),
                300,
            )
            .await
            .unwrap();
            assert_eq!(dup.status, CommandStatus::AwaitingOutcome);
            assert!(dup.receipt.is_none());
            assert_eq!(dup.payload_hash, awaiting.payload_hash);
            assert_eq!(t_re.sent.len(), 0);
            assert_eq!(t_re.lookups, 0);
            assert_eq!(t_re.dest.len(), 1);
            assert_eq!(load_receipt(&pool, "cmd-reconnect").await, None);

            let report = run_drain(&pool, &mut t_re, 400).await.unwrap();
            assert_eq!(report.trigger, QueuedReplayTrigger::NetworkRecovered);
            assert_eq!(report.outcomes.len(), 1);
            let drained = &report.outcomes[0];
            assert_eq!(drained.command_id, "cmd-reconnect");
            assert_eq!(drained.status, CommandStatus::Confirmed);
            assert!(!drained.resent);
            assert_eq!(drained.held, None);
            let drained_receipt = drained.receipt.as_ref().unwrap();
            assert_eq!(drained_receipt.payload_hash, awaiting.payload_hash);
            assert_eq!(drained_receipt.recorded_at, 250);
            assert_eq!(t_re.sent.len(), 0);
            assert_eq!(t_re.lookups, 1);
            assert_eq!(t_re.dest.len(), 1);
            let stored = load_receipt(&pool, "cmd-reconnect").await.unwrap();
            assert_eq!(stored.outcome, ReceiptOutcome::Confirmed);
            assert_eq!(stored.payload_hash, awaiting.payload_hash);
            assert_eq!(stored.recorded_at, 250);
            assert_eq!(
                count_arg(
                    &pool,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                1
            );
            assert_eq!(
                count_all(&pool, "SELECT count(*) FROM installation_pair_command_receipts").await,
                1
            );

            let mut t_again = FakeTransport {
                dest: vec![peer_receipt.clone()],
                ..Default::default()
            };
            let dup2 = run_prepare(
                &pool,
                &mut t_again,
                cmd_input("cmd-reconnect", "room_charge.amount", 1500),
                500,
            )
            .await
            .unwrap();
            assert_eq!(dup2.status, CommandStatus::Confirmed);
            assert_eq!(dup2.payload_hash, awaiting.payload_hash);
            assert_eq!(
                dup2.receipt.as_ref().unwrap().payload_hash,
                awaiting.payload_hash
            );
            assert_eq!(t_again.sent.len(), 0);
            assert_eq!(t_again.lookups, 0);
            assert_eq!(t_again.dest.len(), 1);

            let verified = run_verify(&pool, &mut t_again, "cmd-reconnect", 510)
                .await
                .unwrap();
            assert_eq!(verified.status, CommandStatus::Confirmed);
            assert!(verified.receipt.is_some());
            assert_eq!(t_again.sent.len(), 0);
            assert_eq!(t_again.lookups, 0);

            let conflicted = run_prepare(
                &pool,
                &mut t_again,
                cmd_input("cmd-reconnect", "room_charge.amount", 1400),
                520,
            )
            .await
            .unwrap();
            assert_eq!(conflicted.status, CommandStatus::Conflicted);
            assert_eq!(conflicted.payload_hash, awaiting.payload_hash);
            assert_eq!(
                conflicted.receipt.as_ref().unwrap().payload_hash,
                awaiting.payload_hash
            );
            assert_eq!(t_again.sent.len(), 0);
            assert_eq!(t_again.dest.len(), 1);
            assert_eq!(
                load_intent(&pool, "cmd-reconnect").await,
                Some(expected_intent("cmd-reconnect", 1500, 200, Some(200)))
            );
            assert_eq!(
                load_receipt(&pool, "cmd-reconnect").await.unwrap().outcome,
                ReceiptOutcome::Confirmed
            );

            let mut t_lost_x = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let awaiting_x = run_prepare(
                &pool,
                &mut t_lost_x,
                cmd_input("cmd-reconnect-x", "room_charge.amount", 1600),
                600,
            )
            .await
            .unwrap();
            assert_eq!(awaiting_x.status, CommandStatus::AwaitingOutcome);
            assert_eq!(t_lost_x.dest.len(), 1);
            save_binding(&pool, binding("cmd-reconnect-x", 590)).await;
            let mut tampered = t_lost_x.dest[0].clone();
            tampered.payload_hash =
                expected_intent("cmd-reconnect-x", 1700, 600, Some(600)).payload_hash;
            let tampered_hash = tampered.payload_hash.clone();
            let mut t_x = FakeTransport {
                dest: vec![tampered],
                ..Default::default()
            };
            let report_x = run_drain(&pool, &mut t_x, 700).await.unwrap();
            assert_eq!(report_x.outcomes.len(), 1);
            let denied = &report_x.outcomes[0];
            assert_eq!(denied.command_id, "cmd-reconnect-x");
            assert_eq!(denied.status, CommandStatus::Conflicted);
            assert!(!denied.resent);
            assert_eq!(
                denied.receipt.as_ref().unwrap().payload_hash,
                tampered_hash
            );
            assert_eq!(t_x.sent.len(), 0);
            assert_eq!(t_x.lookups, 1);
            assert_eq!(t_x.dest.len(), 1);
            let stored_x = load_receipt(&pool, "cmd-reconnect-x").await.unwrap();
            assert_eq!(stored_x.outcome, ReceiptOutcome::Conflicted);
            assert_eq!(stored_x.payload_hash, awaiting_x.payload_hash);
            assert_eq!(
                load_intent(&pool, "cmd-reconnect-x").await,
                Some(expected_intent("cmd-reconnect-x", 1600, 600, Some(600)))
            );
            assert_eq!(
                count_all(&pool, "SELECT count(*) FROM installation_pair_commands").await,
                2
            );
            assert_eq!(
                count_all(&pool, "SELECT count(*) FROM installation_pair_command_receipts").await,
                2
            );
        })
    });
}

#[test]
fn expired_policy_holds_queued_drain_after_restart() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            let proposed = run_propose(&pool, propose()).await.unwrap();
            assert_eq!(proposed.state, PairState::Proposed);
            let active = run_decide(&pool, decide()).await.unwrap();
            assert_eq!(active.state, PairState::Active);
            seed_grant(&pool).await;
            let mut expired = policy("room_charge.amount");
            expired.fresh_until = Some(500);
            let policies = vec![expired, policy("room_charge.locked")];
            let grants = accesses();
            PgUnitOfWork::new(pool.clone())
                .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let policies = policies.clone();
                    let grants = grants.clone();
                    Box::pin(async move {
                        let mut repository = PgFieldSharing::new(connection);
                        repository
                            .save_field_sharing_policies(&policies, &grants)
                            .await
                    })
                })
                .await
                .unwrap();
            let mut t_lost = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let lost = run_prepare(
                &pool,
                &mut t_lost,
                cmd_input("cmd-exp", "room_charge.amount", 1500),
                200,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome);
            save_binding(&pool, binding("cmd-exp", 180)).await;
            let mut t_drain = FakeTransport::default();
            let report = run_drain(&pool, &mut t_drain, 600).await.unwrap();
            assert_eq!(report.outcomes.len(), 1);
            assert_eq!(report.outcomes[0].command_id, "cmd-exp");
            assert_eq!(report.outcomes[0].status, CommandStatus::AwaitingOutcome);
            assert_eq!(
                report.outcomes[0].held.as_deref(),
                Some("SNAPSHOT_STALE")
            );
            assert!(!report.outcomes[0].resent);
            assert!(report.outcomes[0].receipt.is_none());
            assert_eq!(t_drain.sent.len(), 0);
            assert_eq!(load_receipt(&pool, "cmd-exp").await, None);
            assert_eq!(
                load_intent(&pool, "cmd-exp").await,
                Some(expected_intent("cmd-exp", 1500, 200, Some(200)))
            );
        })
    });
}

async fn read_grants(pool: &DatabasePool) -> Vec<PairAppGrant> {
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<PairAppGrant>, BusinessError, _>(TransactionOptions::default(), |connection| {
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                erpx_identity_access_server::public::field_sharing::PairAppGrantRepository::load_app_grants(&mut repository, "pair-1").await
            })
        })
        .await
        .unwrap()
}

async fn revoke_grant(pool: &DatabasePool) {
    let current = read_grants(pool).await;
    let expected = pair_app_grant_revision(&pair_id(), &current).unwrap();
    let batch = AppGrantBatch {
        pair_id: pair_id(),
        expected_revision: expected,
        changes: vec![AppGrantChange::Revoke {
            package_id: "pos".to_owned(),
            expected_version: 1,
        }],
        idempotency_key: "cmd-grant-revoke-0001".to_owned(),
    };
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let batch = batch.clone();
            Box::pin(async move {
                let catalog = catalog();
                let mut repository = PgFieldSharing::new(connection);
                apply_pair_app_grant_batch(&mut repository, &catalog, &batch, 400).await
            })
        })
        .await
        .unwrap();
}

#[test]
fn expired_pair_holds_queued_drain_after_restart() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            let mut proposed_in = propose();
            proposed_in.expires_at = Some(500);
            let proposed = run_propose(&pool, proposed_in).await.unwrap();
            assert_eq!(proposed.state, PairState::Proposed);
            let active = run_decide(&pool, decide()).await.unwrap();
            assert_eq!(active.state, PairState::Active);
            seed_grant(&pool).await;
            seed_policies(&pool).await;
            let mut t_lost = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let lost = run_prepare(
                &pool,
                &mut t_lost,
                cmd_input("cmd-grant-exp", "room_charge.amount", 1500),
                200,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome);
            save_binding(&pool, binding("cmd-grant-exp", 180)).await;
            let mut t_drain = FakeTransport::default();
            let report = run_drain(&pool, &mut t_drain, 600).await.unwrap();
            assert_eq!(report.outcomes.len(), 1);
            assert_eq!(report.outcomes[0].command_id, "cmd-grant-exp");
            assert_eq!(report.outcomes[0].status, CommandStatus::AwaitingOutcome);
            assert_eq!(
                report.outcomes[0].held.as_deref(),
                Some("INSTALLATION_PAIR_EXPIRED")
            );
            assert!(!report.outcomes[0].resent);
            assert!(report.outcomes[0].receipt.is_none());
            assert_eq!(t_drain.sent.len(), 0);
            assert_eq!(load_receipt(&pool, "cmd-grant-exp").await, None);
            let report = run_drain(&pool, &mut t_drain, 610).await.unwrap();
            assert_eq!(report.outcomes.len(), 1);
            assert_eq!(report.outcomes[0].command_id, "cmd-grant-exp");
            assert_eq!(
                report.outcomes[0].held.as_deref(),
                Some("INSTALLATION_PAIR_EXPIRED")
            );
            assert!(!report.outcomes[0].resent);
            assert_eq!(t_drain.sent.len(), 0);
            assert_eq!(load_receipt(&pool, "cmd-grant-exp").await, None);
            assert_eq!(
                load_intent(&pool, "cmd-grant-exp").await,
                Some(expected_intent("cmd-grant-exp", 1500, 200, Some(200)))
            );
        })
    });
}

#[test]
fn revoked_app_grant_holds_queued_drain_after_restart() {
    with_database(|pool| {
        Box::pin(async move {
            migrate(&pool).await;
            let proposed = run_propose(&pool, propose()).await.unwrap();
            assert_eq!(proposed.state, PairState::Proposed);
            let active = run_decide(&pool, decide()).await.unwrap();
            assert_eq!(active.state, PairState::Active);
            seed_grant(&pool).await;
            seed_policies(&pool).await;
            let mut t_lost = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let lost = run_prepare(
                &pool,
                &mut t_lost,
                cmd_input("cmd-grant-revoked", "room_charge.amount", 1500),
                200,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome);
            save_binding(&pool, binding("cmd-grant-revoked", 180)).await;
            revoke_grant(&pool).await;
            let grants = read_grants(&pool).await;
            assert_eq!(grants.len(), 1);
            assert_eq!(grants[0].state.as_str(), "revoked");
            let mut t_drain = FakeTransport::default();
            let report = run_drain(&pool, &mut t_drain, 600).await.unwrap();
            assert_eq!(report.outcomes.len(), 1);
            assert_eq!(report.outcomes[0].command_id, "cmd-grant-revoked");
            assert_eq!(report.outcomes[0].status, CommandStatus::AwaitingOutcome);
            assert_eq!(
                report.outcomes[0].held.as_deref(),
                Some("PAIR_APP_GRANT_REVOKED")
            );
            assert!(!report.outcomes[0].resent);
            assert!(report.outcomes[0].receipt.is_none());
            assert_eq!(t_drain.sent.len(), 0);
            assert_eq!(load_receipt(&pool, "cmd-grant-revoked").await, None);
            let report = run_drain(&pool, &mut t_drain, 610).await.unwrap();
            assert_eq!(report.outcomes.len(), 1);
            assert_eq!(report.outcomes[0].command_id, "cmd-grant-revoked");
            assert_eq!(
                report.outcomes[0].held.as_deref(),
                Some("PAIR_APP_GRANT_REVOKED")
            );
            assert!(!report.outcomes[0].resent);
            assert_eq!(t_drain.sent.len(), 0);
            assert_eq!(load_receipt(&pool, "cmd-grant-revoked").await, None);
            assert_eq!(
                load_intent(&pool, "cmd-grant-revoked").await,
                Some(expected_intent("cmd-grant-revoked", 1500, 200, Some(200)))
            );
        })
    });
}
