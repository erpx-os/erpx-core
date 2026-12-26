use erpx_identity_access_server::public::field_sharing::{
    admit_field_export, admit_field_read, admit_field_write, admit_field_write_with_tombstones,
    apply_pair_app_grant_batch, decide_field_sharing_with_tombstones, decide_installation_pair,
    detach_installation_pair_with_clearance, drain_pair_command_queue,
    prepare_and_send_pair_command, propose_installation_pair, revoke_installation_pair,
    verify_pair_command, AppGrantBatch, AppGrantChange, CommandEnvelope, CommandInput,
    CommandIntent, CommandReceipt, CommandStatus, CommandTransportOutcome, DecidePair,
    DetachApproval, DetachWithClearanceOutcome, FieldAccess, FieldAccessGrant, FieldClass,
    FieldDisposition, FieldRevocationTombstone, FieldSharingError, FieldSharingKey,
    FieldSharingPolicy, InstallationId, InstallationPair, PairCommandRepository,
    PairCommandTransport, PairDirection, PairFuture, PairState, PgFieldSharing, ProposePair,
    ReceiptOutcome, RevocationScope, SharingDisposition, TransportReply, pair_app_grant_revision,
    CommandCallerBinding, InstallationPairRepository, QueuedReplayReport, QueuedReplayTrigger,
};
use erpx_identity_access_server::public::permission_catalog::{
    PermissionAvailability, PermissionCatalog, PermissionEdition, PermissionMetadata,
    PermissionNamespace,
};
use erpx_platform_runtime_server::public::postgres::{
    connect_pool, load_migrations, migrate_database, DatabaseConfig, DatabasePool, MigrationTrack,
    PgTransactionError, PgUnitOfWork, PoolLimits, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, HoldingId, RecordId, UserId};
use sqlx::{postgres::PgConnectOptions, AssertSqlSafe, Connection, PgConnection, Row};
use std::{
    future::Future,
    str::FromStr,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

fn pid(value: &str) -> RecordId {
    RecordId::new(value).unwrap()
}

fn revision() -> String {
    "a".repeat(64)
}

fn fingerprint() -> String {
    "b".repeat(64)
}

fn propose(pair: &str) -> ProposePair {
    ProposePair {
        id: pid(pair),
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

fn code_of(error: &FieldSharingError) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(error) => panic!("unexpected persistence failure: {error}"),
    }
}

fn pos_key(field_id: &str) -> FieldSharingKey {
    FieldSharingKey {
        app_id: "pos".to_owned(),
        module_id: "pos".to_owned(),
        record_type: "room_charge".to_owned(),
        field_id: field_id.to_owned(),
    }
}

fn crm_key(field_id: &str) -> FieldSharingKey {
    FieldSharingKey {
        app_id: "crm".to_owned(),
        module_id: "crm".to_owned(),
        record_type: "customer".to_owned(),
        field_id: field_id.to_owned(),
    }
}

fn policy(
    pair: &str,
    app_id: &str,
    module_id: &str,
    record_type: &str,
    field_id: &str,
    purpose: &str,
    fresh_until: Option<i64>,
) -> FieldSharingPolicy {
    FieldSharingPolicy {
        pair_id: pid(pair),
        app_id: app_id.to_owned(),
        module_id: module_id.to_owned(),
        record_type: record_type.to_owned(),
        field_id: field_id.to_owned(),
        sharing: SharingDisposition::Shareable,
        purpose: purpose.to_owned(),
        approver_person_id: "person-peer".to_owned(),
        effective_at: 150,
        grant_revision: revision(),
        version: 1,
        field_class: Some(FieldClass::Normal),
        fresh_until,
    }
}

fn pos_policy(pair: &str, field_id: &str) -> FieldSharingPolicy {
    policy(pair, "pos", "pos", "room_charge", field_id, "charge", Some(2_000_000))
}

fn pos_accesses() -> Vec<FieldAccessGrant> {
    vec![
        FieldAccessGrant {
            key: pos_key("room_charge.amount"),
            access: FieldAccess {
                disposition: FieldDisposition::Ranged { min: 0, max: 100_000 },
                can_read: true,
                can_write: true,
                can_export: true,
            },
        },
        FieldAccessGrant {
            key: pos_key("room_charge.locked"),
            access: FieldAccess {
                disposition: FieldDisposition::Locked,
                can_read: true,
                can_write: true,
                can_export: true,
            },
        },
    ]
}

fn cmd_input(command_id: &str, pair: &str, amount: i64) -> CommandInput {
    CommandInput {
        command_id: command_id.to_owned(),
        pair_id: pid(pair),
        package_id: "pos".to_owned(),
        kind: "charge_to_room".to_owned(),
        purpose: "charge".to_owned(),
        fields: vec![(pos_key("room_charge.amount"), amount)],
        target: None,
    }
}

fn binding(command_id: &str, pair: &str, submitted_at: i64) -> CommandCallerBinding {
    CommandCallerBinding {
        command_id: command_id.to_owned(),
        pair_id: pid(pair),
        company_id: CompanyId::new("company-1").unwrap(),
        holding_id: HoldingId::new("holding-1").unwrap(),
        branch_id: pid("branch-1"),
        user_id: UserId::new("user-original").unwrap(),
        submitted_at,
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
    pair: &str,
    input: DecidePair,
) -> Result<InstallationPair, FieldSharingError> {
    let pair = pair.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<InstallationPair, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let pair = pair.clone();
                let input = input.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    decide_installation_pair(&mut repository, &pair, &input, 200).await
                })
            },
        )
        .await
}

async fn seed_grant(pool: &DatabasePool, pair: &str) {
    let empty = pair_app_grant_revision(&pid(pair), &[]).unwrap();
    let batch = AppGrantBatch {
        pair_id: pid(pair),
        expected_revision: empty,
        changes: vec![AppGrantChange::Upsert {
            package_id: "pos".to_owned(),
            directions: vec![PairDirection::Transact],
            permission_ids: vec!["pos.sell".to_owned()],
            expected_version: 0,
        }],
        idempotency_key: format!("exit33-grant-{pair}"),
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

async fn load_pair(pool: &DatabasePool, pair: &str) -> Option<InstallationPair> {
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

async fn save_pair_run(
    pool: &DatabasePool,
    pair: &InstallationPair,
) -> Result<InstallationPair, FieldSharingError> {
    let pair = pair.clone();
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

async fn load_policies(pool: &DatabasePool, pair: &str) -> Vec<FieldSharingPolicy> {
    let pair = pair.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<FieldSharingPolicy>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let pair = pair.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    InstallationPairRepository::load_policies(&mut repository, &pair).await
                })
            },
        )
        .await
        .unwrap()
}

async fn load_accesses(pool: &DatabasePool, pair: &str) -> Vec<FieldAccessGrant> {
    let pair = pair.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<FieldAccessGrant>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let pair = pair.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    repository.load_field_accesses(&pair).await
                })
            },
        )
        .await
        .unwrap()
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

async fn run_drain(
    pool: &DatabasePool,
    transport: &mut FakeTransport,
    pair: &str,
    now: i64,
) -> Result<QueuedReplayReport, FieldSharingError> {
    let pair = pair.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run_with_context::<QueuedReplayReport, BusinessError, FakeTransport, _>(
            TransactionOptions::default(),
            transport,
            move |connection, transport| {
                let pair = pair.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    drain_pair_command_queue(
                        &mut repository,
                        transport,
                        &pair,
                        QueuedReplayTrigger::NetworkRecovered,
                        now,
                    )
                    .await
                })
            },
        )
        .await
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

async fn load_binding(pool: &DatabasePool, command_id: &str) -> Option<CommandCallerBinding> {
    let command_id = command_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Option<CommandCallerBinding>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let command_id = command_id.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    repository.load_command_caller_binding(&command_id).await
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

async fn save_receipt(pool: &DatabasePool, receipt: CommandReceipt) {
    PgUnitOfWork::new(pool.clone())
        .run::<(), BusinessError, _>(TransactionOptions::default(), move |connection| {
            let receipt = receipt.clone();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                repository.save_command_receipt(&receipt).await
            })
        })
        .await
        .unwrap();
}

async fn run_detach(
    pool: &DatabasePool,
    pair: &str,
    expected_version: i64,
    approval: DetachApproval,
    now: i64,
) -> Result<DetachWithClearanceOutcome, FieldSharingError> {
    let pair = pair.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<DetachWithClearanceOutcome, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let pair = pair.clone();
                let approval = approval.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    detach_installation_pair_with_clearance(
                        &mut repository,
                        &pair,
                        expected_version,
                        &approval,
                        now,
                    )
                    .await
                })
            },
        )
        .await
}

async fn run_revoke(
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

async fn seed_pos_pair(pool: &DatabasePool, pair: &str) -> InstallationPair {
    run_propose(pool, propose(pair)).await.unwrap();
    let active = run_decide(pool, pair, decide()).await.unwrap();
    assert_eq!(active.state, PairState::Active);
    seed_grant(pool, pair).await;
    let policies = vec![
        pos_policy(pair, "room_charge.amount"),
        pos_policy(pair, "room_charge.locked"),
    ];
    save_policies(pool, policies, pos_accesses()).await.unwrap();
    active
}

async fn copy_pair_register(
    source: &DatabasePool,
    target: &DatabasePool,
    pair: &str,
) -> InstallationPair {
    let loaded = load_pair(source, pair).await.unwrap();
    let saved = save_pair_run(target, &loaded).await.unwrap();
    let policies = load_policies(source, pair).await;
    let accesses = load_accesses(source, pair).await;
    save_policies(target, policies, accesses).await.unwrap();
    saved
}

fn approval_for(pair: &InstallationPair) -> DetachApproval {
    DetachApproval {
        branch_approver_person_id: "person-branch".to_owned(),
        branch_approver_user_id: UserId::new("user-branch").unwrap(),
        centre_approver_person_id: "person-peer".to_owned(),
        centre_approver_user_id: UserId::new("user-peer").unwrap(),
        grant_revision: pair.grant_revision.clone(),
        manifest_ref: "manifest-exit33".to_owned(),
        rollback_plan_ref: "rollback-exit33".to_owned(),
        replacement_sign_in_approved: true,
    }
}

async fn seed_proof(pool: &DatabasePool, pair: &InstallationPair, verified_at: i64) {
    sqlx::query(
        "INSERT INTO installation_pair_detach_successor_proofs(pair_id,pair_version,agreement_ref,\
         grant_revision,branch_approver_person_id,branch_approver_user_id,centre_approver_person_id,\
         centre_approver_user_id,replacement_sign_in_approved,verified_at,manifest_ref,rollback_plan_ref,\
         created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14)",
    )
    .bind(pair.id.as_str())
    .bind(pair.version)
    .bind(&pair.agreement_ref)
    .bind(&pair.grant_revision)
    .bind("person-branch")
    .bind("user-branch")
    .bind("person-peer")
    .bind("user-peer")
    .bind(true)
    .bind(verified_at)
    .bind("manifest-exit33")
    .bind("rollback-exit33")
    .bind(verified_at)
    .bind(verified_at)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn load_tombstones(pool: &DatabasePool, pair: &str) -> Vec<FieldRevocationTombstone> {
    let pair = pair.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Vec<FieldRevocationTombstone>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let pair = pair.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    InstallationPairRepository::load_revocation_tombstones(&mut repository, &pair).await
                })
            },
        )
        .await
        .unwrap()
}

async fn seed_field_tombstone(pool: &DatabasePool, field_id: &str, revoked_at: i64) {
    sqlx::query(
        "INSERT INTO installation_pair_field_revocations(pair_id,scope,app_id,module_id,\
         record_type,field_id,grant_revision,field_version,revoked_at,approver_person_id,\
         reason,retention,evidence_under_hold,created_at,updated_at) VALUES \
         ('pair-1','field','pos','pos','room_charge',$1,$2,1,$3,'person-peer',\
         'field-exception','retain',true,$3,$3) \
         ON CONFLICT(pair_id,scope,app_id,module_id,record_type,field_id,field_version) DO NOTHING",
    )
    .bind(field_id)
    .bind(revision())
    .bind(revoked_at)
    .execute(pool.raw())
    .await
    .unwrap();
}

fn nested_cmd(command_id: &str, pair: &str, field_id: &str, value: i64) -> CommandInput {
    CommandInput {
        command_id: command_id.to_owned(),
        pair_id: pid(pair),
        package_id: "pos".to_owned(),
        kind: "charge_to_room".to_owned(),
        purpose: "charge".to_owned(),
        fields: vec![(pos_key(field_id), value)],
        target: None,
    }
}

fn find_policy<'a>(
    policies: &'a [FieldSharingPolicy],
    field_id: &str,
) -> &'a FieldSharingPolicy {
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

async fn drop_owned(admin: &mut PgConnection, name: &str, lease: &str) {
    let ownership = sqlx::query(
        "SELECT pg_get_userbyid(datdba)::text owner,shobj_description(oid,'pg_database') lease \
         FROM pg_database WHERE datname=$1",
    )
    .bind(name)
    .fetch_one(&mut *admin)
    .await
    .unwrap();
    assert_eq!(ownership.get::<String, _>("owner"), "erpx_test_admin");
    assert_eq!(ownership.get::<String, _>("lease"), lease);
    for attempt in 0..30 {
        match sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut *admin)
            .await
        {
            Ok(_) => break,
            Err(error)
                if error.as_database_error().and_then(|e| e.code()).as_deref() == Some("55006")
                    && attempt < 29 =>
            {
                tokio::time::sleep(Duration::from_millis(100)).await
            }
            Err(error) => panic!(
                "owned test database cleanup failed (SQLSTATE {:?})",
                error.as_database_error().and_then(|e| e.code())
            ),
        }
    }
}

fn with_two_databases<F, Fut>(test: F)
where
    F: FnOnce(DatabasePool, DatabasePool, PgConnectOptions, String, String) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send + 'static,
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
        let role = sqlx::query(
            "SELECT current_user::text AS role,rolsuper,rolcreatedb,rolcreaterole \
             FROM pg_roles WHERE rolname=current_user",
        )
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert_eq!(role.get::<String, _>("role"), "erpx_test_admin");
        assert!(!role.get::<bool, _>("rolsuper"));
        assert!(role.get::<bool, _>("rolcreatedb"));
        assert!(!role.get::<bool, _>("rolcreaterole"));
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
        let name_a = format!("erpx_dev_rust_exit33a_{token}");
        let name_b = format!("erpx_dev_rust_exit33b_{token}");
        let lease_a = format!("erpx-rust-exit33-a:{token}");
        let lease_b = format!("erpx-rust-exit33-b:{token}");
        for (name, lease) in [(&name_a, &lease_a), (&name_b, &lease_b)] {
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
        }
        let limits = PoolLimits {
            max_connections: 4,
            acquire_timeout: Duration::from_secs(5),
        };
        let pool_a = connect_pool(
            &DatabaseConfig::from_options(admin_options.clone().database(&name_a)).unwrap(),
            limits.clone(),
        )
        .await
        .unwrap();
        let pool_b = connect_pool(
            &DatabaseConfig::from_options(admin_options.clone().database(&name_b)).unwrap(),
            limits,
        )
        .await
        .unwrap();
        let result = tokio::spawn(test(
            pool_a.clone(),
            pool_b.clone(),
            admin_options.clone(),
            name_a.clone(),
            name_b.clone(),
        ))
        .await;
        pool_a.close().await;
        pool_b.close().await;
        drop_owned(&mut admin, &name_a, &lease_a).await;
        drop_owned(&mut admin, &name_b, &lease_b).await;
        if let Err(error) = result {
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            panic!("native database test was cancelled");
        }
    });
}

#[test]
fn exit_detach_and_revoke_fence_pair_traffic_and_preserve_survivor() {
    with_two_databases(|centre, branch, _options, _name_a, _name_b| {
        Box::pin(async move {
            migrate(&centre).await;
            migrate(&branch).await;
            let active1 = seed_pos_pair(&centre, "pair-1").await;
            run_propose(&branch, propose("pair-1")).await.unwrap();
            run_decide(&branch, "pair-1", decide()).await.unwrap();

            let mut t1 = FakeTransport::default();
            let confirmed = run_prepare(
                &centre,
                &mut t1,
                cmd_input("cmd-exit33-ok", "pair-1", 1500),
                400,
            )
            .await
            .unwrap();
            assert_eq!(confirmed.status, CommandStatus::Confirmed);
            assert_eq!(t1.sent.len(), 1);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                1
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-exit33-ok"
                )
                .await,
                1
            );

            let mut t2 = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let lost = run_prepare(
                &centre,
                &mut t2,
                cmd_input("cmd-exit33-lost", "pair-1", 1500),
                450,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome);
            assert!(lost.receipt.is_none());
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                2
            );

            seed_proof(&centre, &active1, 4000).await;
            let blocked = run_detach(
                &centre,
                "pair-1",
                active1.version,
                approval_for(&active1),
                5000,
            )
            .await
            .unwrap_err();
            assert_eq!(code_of(&blocked), "DETACH_WORK_UNRESOLVED");
            assert_eq!(
                load_pair(&centre, "pair-1").await.unwrap().state,
                PairState::Active
            );

            save_receipt(&centre, t2.dest[0].clone()).await;
            let detached = run_detach(
                &centre,
                "pair-1",
                active1.version,
                approval_for(&active1),
                5100,
            )
            .await
            .unwrap();
            assert_eq!(detached.pair.state, PairState::Detached);
            assert_eq!(detached.pair.version, active1.version + 1);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_field_revocations \
                     WHERE pair_id=$1 AND scope='pair'",
                    "pair-1"
                )
                .await,
                1
            );

            let mut t3 = FakeTransport::default();
            let denied = run_prepare(
                &centre,
                &mut t3,
                cmd_input("cmd-exit33-after", "pair-1", 1500),
                5200,
            )
            .await
            .unwrap_err();
            assert_eq!(code_of(&denied), "INSTALLATION_PAIR_DETACHED");
            assert_eq!(t3.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                2
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts \
                     WHERE command_id=$1",
                    "cmd-exit33-after"
                )
                .await,
                0
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_callers \
                     WHERE command_id=$1",
                    "cmd-exit33-after"
                )
                .await,
                0
            );

            let detached_pair = load_pair(&centre, "pair-1").await.unwrap();
            let policies = load_policies(&centre, "pair-1").await;
            let accesses = load_accesses(&centre, "pair-1").await;
            let amount_policy = find_policy(&policies, "room_charge.amount");
            let amount_access = find_access(&accesses, "room_charge.amount");
            assert_eq!(
                admit_field_write(
                    &detached_pair,
                    amount_policy,
                    amount_access,
                    1500,
                    &revision(),
                    5200
                )
                .unwrap_err()
                .code,
                "INSTALLATION_PAIR_DETACHED"
            );

            let terminal = run_revoke(&centre, "pair-1", detached_pair.version, 5300)
                .await
                .unwrap_err();
            assert_eq!(code_of(&terminal), "INSTALLATION_PAIR_TERMINAL");
            let mut frozen = load_pair(&centre, "pair-1").await.unwrap();
            assert_eq!(
                frozen.resume(frozen.version, 5300).unwrap_err().code,
                "INSTALLATION_PAIR_TERMINAL"
            );

            assert_eq!(
                load_pair(&branch, "pair-1").await.unwrap().state,
                PairState::Active
            );
            branch.close().await;

            let active2 = seed_pos_pair(&centre, "pair-2").await;
            let mut t4 = FakeTransport::default();
            let survivor = run_prepare(
                &centre,
                &mut t4,
                cmd_input("cmd-exit33-survivor", "pair-2", 1500),
                5400,
            )
            .await
            .unwrap();
            assert_eq!(survivor.status, CommandStatus::Confirmed);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-2"
                )
                .await,
                1
            );

            let revoked = run_revoke(&centre, "pair-2", active2.version, 5500)
                .await
                .unwrap();
            assert_eq!(revoked.state, PairState::Revoked);
            let mut t5 = FakeTransport::default();
            let denied2 = run_prepare(
                &centre,
                &mut t5,
                cmd_input("cmd-exit33-after-revoke", "pair-2", 1500),
                5600,
            )
            .await
            .unwrap_err();
            assert_eq!(code_of(&denied2), "INSTALLATION_PAIR_REVOKED");
            assert_eq!(t5.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-2"
                )
                .await,
                1
            );
            assert_eq!(
                count_all(&centre, "SELECT count(*) FROM installation_pair_commands").await,
                3
            );
        })
    });
}

#[test]
fn exit_register_migration_preserves_per_field_exceptions() {
    with_two_databases(|centre, branch, options, name_a, _name_b| {
        Box::pin(async move {
            migrate(&centre).await;
            migrate(&branch).await;
            let active = run_propose(&branch, propose("pair-1")).await.unwrap();
            assert_eq!(active.state, PairState::Proposed);
            let active = run_decide(&branch, "pair-1", decide()).await.unwrap();
            assert_eq!(active.state, PairState::Active);

            let metric_policy = policy(
                "pair-1",
                "crm",
                "crm",
                "customer",
                "customer.metric",
                "contact",
                Some(1_000),
            );
            let locked_policy = policy(
                "pair-1",
                "crm",
                "crm",
                "customer",
                "customer.locked",
                "contact",
                Some(2_000_000),
            );
            let metric_access = FieldAccess {
                disposition: FieldDisposition::Ranged { min: 2_000, max: 3_000 },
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
            save_policies(
                &branch,
                vec![metric_policy, locked_policy],
                vec![
                    FieldAccessGrant {
                        key: crm_key("customer.metric"),
                        access: metric_access,
                    },
                    FieldAccessGrant {
                        key: crm_key("customer.locked"),
                        access: locked_access,
                    },
                ],
            )
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO installation_pair_field_sharing(pair_id,app_id,module_id,record_type,\
                 field_id,sharing,purpose,approver_person_id,effective_at,grant_revision,version,\
                 fresh_until,created_at,updated_at) VALUES \
                 ('pair-1','crm','crm','customer','customer.legacy','shareable','contact',\
                 'person-peer',150,$1,1,2000000,100,100)",
            )
            .bind(revision())
            .execute(branch.raw())
            .await
            .unwrap();

            let branch_policies = load_policies(&branch, "pair-1").await;
            let branch_accesses = load_accesses(&branch, "pair-1").await;
            assert_eq!(branch_policies.len(), 3);
            assert_eq!(branch_accesses.len(), 3);
            assert_eq!(
                count_arg(
                    &branch,
                    "SELECT count(*) FROM installation_pair_field_sharing WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                3
            );

            let copied = copy_pair_register(&branch, &centre, "pair-1").await;
            assert_eq!(copied.state, PairState::Active);
            assert_eq!(copied.version, active.version);
            assert_eq!(load_policies(&centre, "pair-1").await, branch_policies);
            assert_eq!(load_accesses(&centre, "pair-1").await, branch_accesses);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_field_sharing WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                3
            );

            let centre_pair = load_pair(&centre, "pair-1").await.unwrap();
            let policies = load_policies(&centre, "pair-1").await;
            let accesses = load_accesses(&centre, "pair-1").await;
            let metric_row = find_policy(&policies, "customer.metric");
            let metric_rule = find_access(&accesses, "customer.metric");
            admit_field_write(&centre_pair, metric_row, metric_rule, 2_500, &revision(), 200)
                .unwrap();
            assert_eq!(
                admit_field_write(&centre_pair, metric_row, metric_rule, 3_500, &revision(), 200)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_VALUE_OUT_OF_RANGE"
            );
            admit_field_read(&centre_pair, metric_row, metric_rule, &revision(), 200).unwrap();
            admit_field_export(&centre_pair, metric_row, metric_rule, &revision(), 200).unwrap();
            assert_eq!(
                admit_field_write(&centre_pair, metric_row, metric_rule, 2_500, &revision(), 1_000)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_POLICY_EXPIRED"
            );
            assert_eq!(
                admit_field_read(&centre_pair, metric_row, metric_rule, &revision(), 1_000)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_POLICY_EXPIRED"
            );

            let locked_row = find_policy(&policies, "customer.locked");
            let locked_rule = find_access(&accesses, "customer.locked");
            assert_eq!(
                admit_field_write(&centre_pair, locked_row, locked_rule, 2_500, &revision(), 200)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_LOCKED"
            );
            admit_field_read(&centre_pair, locked_row, locked_rule, &revision(), 200).unwrap();
            assert_eq!(
                admit_field_export(&centre_pair, locked_row, locked_rule, &revision(), 200)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_EXPORT_DENIED"
            );

            let legacy_row = find_policy(&policies, "customer.legacy");
            let legacy_rule = find_access(&accesses, "customer.legacy");
            assert_eq!(legacy_rule, &FieldAccess::DENY_ALL);
            assert_eq!(legacy_row.field_class, None);
            assert_eq!(
                admit_field_write(&centre_pair, legacy_row, legacy_rule, 2_500, &revision(), 200)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_NOT_SHAREABLE"
            );
            assert_eq!(
                admit_field_read(&centre_pair, legacy_row, legacy_rule, &revision(), 200)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_NOT_SHAREABLE"
            );
            assert_eq!(
                admit_field_export(&centre_pair, legacy_row, legacy_rule, &revision(), 200)
                    .unwrap_err()
                    .code,
                "FIELD_SHARING_NOT_SHAREABLE"
            );

            assert_eq!(
                count_all(
                    &centre,
                    "SELECT count(*) FROM information_schema.columns \
                     WHERE table_name='installation_pair_field_sharing' \
                     AND (column_name ILIKE '%retention%' OR column_name ILIKE '%detach%')"
                )
                .await,
                0
            );
            assert_eq!(
                count_all(
                    &centre,
                    "SELECT count(*) FROM information_schema.columns \
                     WHERE table_name='installation_pair_field_revocations' \
                     AND column_name='retention'"
                )
                .await,
                1
            );

            centre.close().await;
            let restarted = connect_pool(
                &DatabaseConfig::from_options(options.database(&name_a)).unwrap(),
                PoolLimits {
                    max_connections: 4,
                    acquire_timeout: Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            let restarted_pair = load_pair(&restarted, "pair-1").await.unwrap();
            let restarted_policies = load_policies(&restarted, "pair-1").await;
            let restarted_accesses = load_accesses(&restarted, "pair-1").await;
            assert_eq!(
                admit_field_write(
                    &restarted_pair,
                    find_policy(&restarted_policies, "customer.locked"),
                    find_access(&restarted_accesses, "customer.locked"),
                    2_500,
                    &revision(),
                    200
                )
                .unwrap_err()
                .code,
                "FIELD_SHARING_LOCKED"
            );
            admit_field_write(
                &restarted_pair,
                find_policy(&restarted_policies, "customer.metric"),
                find_access(&restarted_accesses, "customer.metric"),
                2_500,
                &revision(),
                200,
            )
            .unwrap();
            restarted.close().await;
        })
    });
}

#[test]
fn exit_post_migration_verify_and_drain_resolve_caller_exactly_once() {
    with_two_databases(|centre, branch, _options, _name_a, _name_b| {
        Box::pin(async move {
            migrate(&centre).await;
            migrate(&branch).await;
            seed_pos_pair(&branch, "pair-1").await;

            let mut t_branch = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let lost = run_prepare(
                &branch,
                &mut t_branch,
                cmd_input("cmd-exit33-1", "pair-1", 1500),
                400,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome);
            assert!(lost.receipt.is_none());
            assert_eq!(t_branch.dest.len(), 1);
            save_binding(&branch, binding("cmd-exit33-1", "pair-1", 350)).await;
            assert_eq!(
                count_arg(
                    &branch,
                    "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1",
                    "cmd-exit33-1"
                )
                .await,
                1
            );
            assert_eq!(
                count_arg(
                    &branch,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-exit33-1"
                )
                .await,
                0
            );

            copy_pair_register(&branch, &centre, "pair-1").await;
            seed_grant(&centre, "pair-1").await;
            let branch_intent = load_intent(&branch, "cmd-exit33-1").await.unwrap();
            save_intent(&centre, branch_intent.clone()).await;
            save_binding(&centre, load_binding(&branch, "cmd-exit33-1").await.unwrap()).await;
            assert_eq!(
                load_intent(&centre, "cmd-exit33-1").await.unwrap(),
                branch_intent
            );
            let migrated_binding = load_binding(&centre, "cmd-exit33-1").await.unwrap();
            assert_eq!(migrated_binding.user_id.as_str(), "user-original");
            assert_eq!(migrated_binding.company_id.as_str(), "company-1");
            assert_eq!(migrated_binding.branch_id.as_str(), "branch-1");
            assert_eq!(migrated_binding.pair_id.as_str(), "pair-1");

            let mut t_centre = FakeTransport::default();
            t_centre.dest.push(t_branch.dest[0].clone());
            let verified = run_verify(&centre, &mut t_centre, "cmd-exit33-1", 600)
                .await
                .unwrap();
            assert_eq!(verified.status, CommandStatus::Confirmed);
            assert!(verified.receipt.is_some());
            assert_eq!(t_centre.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-exit33-1"
                )
                .await,
                1
            );

            let verified_again = run_verify(&centre, &mut t_centre, "cmd-exit33-1", 700)
                .await
                .unwrap();
            assert_eq!(verified_again.status, CommandStatus::Confirmed);
            assert_eq!(t_centre.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-exit33-1"
                )
                .await,
                1
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1",
                    "cmd-exit33-1"
                )
                .await,
                1
            );

            let reprepared = run_prepare(
                &centre,
                &mut t_centre,
                cmd_input("cmd-exit33-1", "pair-1", 1500),
                800,
            )
            .await
            .unwrap();
            assert_eq!(reprepared.status, CommandStatus::Confirmed);
            assert_eq!(t_centre.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1",
                    "cmd-exit33-1"
                )
                .await,
                1
            );

            let mut t2 = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let lost2 = run_prepare(
                &centre,
                &mut t2,
                cmd_input("cmd-exit33-2", "pair-1", 1500),
                900,
            )
            .await
            .unwrap();
            assert_eq!(lost2.status, CommandStatus::AwaitingOutcome);
            save_binding(&centre, binding("cmd-exit33-2", "pair-1", 750)).await;
            let mut t_drain = FakeTransport::default();
            t_drain.dest.push(t2.dest[0].clone());
            let report = run_drain(&centre, &mut t_drain, "pair-1", 1000)
                .await
                .unwrap();
            assert_eq!(report.outcomes.len(), 1);
            assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
            assert_eq!(report.outcomes[0].held, None);
            assert!(!report.outcomes[0].resent);
            assert!(report.outcomes[0].receipt.is_some());
            assert_eq!(t_drain.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-exit33-2"
                )
                .await,
                1
            );

            let mut t3 = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let lost3 = run_prepare(
                &centre,
                &mut t3,
                cmd_input("cmd-exit33-3", "pair-1", 1500),
                1100,
            )
            .await
            .unwrap();
            assert_eq!(lost3.status, CommandStatus::AwaitingOutcome);
            let mut t_empty = FakeTransport::default();
            let held_report = run_drain(&centre, &mut t_empty, "pair-1", 1200)
                .await
                .unwrap();
            assert_eq!(held_report.outcomes.len(), 1);
            assert_eq!(
                held_report.outcomes[0].held.as_deref(),
                Some("PAIR_CALLER_BINDING_REQUIRED")
            );
            assert_eq!(
                held_report.outcomes[0].status,
                CommandStatus::AwaitingOutcome
            );
            assert!(!held_report.outcomes[0].resent);
            assert_eq!(t_empty.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-exit33-3"
                )
                .await,
                0
            );

            save_binding(&centre, binding("cmd-exit33-3", "pair-1", 1150)).await;
            let resent_report = run_drain(&centre, &mut t_empty, "pair-1", 1300)
                .await
                .unwrap();
            assert_eq!(resent_report.outcomes.len(), 1);
            assert_eq!(resent_report.outcomes[0].status, CommandStatus::Confirmed);
            assert_eq!(resent_report.outcomes[0].held, None);
            assert!(resent_report.outcomes[0].resent);
            assert_eq!(t_empty.sent.len(), 1);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-exit33-3"
                )
                .await,
                1
            );

            let mut t4 = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let lost4 = run_prepare(
                &centre,
                &mut t4,
                cmd_input("cmd-exit33-4", "pair-1", 1500),
                1400,
            )
            .await
            .unwrap();
            assert_eq!(lost4.status, CommandStatus::AwaitingOutcome);
            save_binding(&centre, binding("cmd-exit33-4", "pair-1", 1350)).await;
            t4.dest[0].payload_hash = "f".repeat(64);
            let conflicted = run_verify(&centre, &mut t4, "cmd-exit33-4", 1500)
                .await
                .unwrap();
            assert_eq!(conflicted.status, CommandStatus::Conflicted);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-exit33-4"
                )
                .await,
                1
            );
            let conflict_row = sqlx::query(
                "SELECT outcome,reason,pair_id FROM installation_pair_command_receipts WHERE command_id='cmd-exit33-4'",
            )
            .fetch_one(centre.raw())
            .await
            .unwrap();
            assert_eq!(conflict_row.get::<String, _>("outcome"), "conflicted");
            assert_eq!(
                conflict_row.get::<String, _>("reason"),
                "PAIR_COMMAND_CONFLICTED"
            );
            assert_eq!(conflict_row.get::<String, _>("pair_id"), "pair-1");

            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                4
            );
            assert_eq!(
                count_all(&centre, "SELECT count(*) FROM installation_pair_command_callers").await,
                4
            );
            assert_eq!(
                count_arg(
                    &branch,
                    "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1",
                    "cmd-exit33-1"
                )
                .await,
                1
            );
            assert_eq!(
                count_arg(
                    &branch,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-exit33-1"
                )
                .await,
                0
            );
        })
    });
}

#[test]
fn exit_revoked_pair_holds_stale_queue_and_receipt_replay() {
    with_two_databases(|centre, branch, _options, _name_a, _name_b| {
        Box::pin(async move {
            migrate(&centre).await;
            migrate(&branch).await;
            let active = seed_pos_pair(&centre, "pair-1").await;

            let mut t1 = FakeTransport::default();
            let confirmed = run_prepare(
                &centre,
                &mut t1,
                cmd_input("cmd-rvx-ok", "pair-1", 1500),
                400,
            )
            .await
            .unwrap();
            assert_eq!(confirmed.status, CommandStatus::Confirmed);

            let mut t2 = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let lost = run_prepare(
                &centre,
                &mut t2,
                cmd_input("cmd-rvx-lost", "pair-1", 1500),
                450,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome);
            let lost_receipt = t2.dest[0].clone();
            save_binding(&centre, binding("cmd-rvx-lost", "pair-1", 425)).await;

            let revoked = run_revoke(&centre, "pair-1", active.version, 500)
                .await
                .unwrap();
            assert_eq!(revoked.state, PairState::Revoked);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_field_revocations \
                     WHERE pair_id=$1 AND scope='pair'",
                    "pair-1"
                )
                .await,
                1
            );
            assert!(load_pair(&branch, "pair-1").await.is_none());

            let mut t_drain = FakeTransport::default();
            let report = run_drain(&centre, &mut t_drain, "pair-1", 600)
                .await
                .unwrap();
            assert_eq!(report.outcomes.len(), 1);
            assert_eq!(report.outcomes[0].command_id, "cmd-rvx-lost");
            assert_eq!(report.outcomes[0].status, CommandStatus::AwaitingOutcome);
            assert_eq!(
                report.outcomes[0].held.as_deref(),
                Some("INSTALLATION_PAIR_REVOKED")
            );
            assert!(!report.outcomes[0].resent);
            assert!(report.outcomes[0].receipt.is_none());
            assert_eq!(t_drain.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-rvx-lost"
                )
                .await,
                0
            );

            let mut t_peer = FakeTransport::default();
            t_peer.dest.push(lost_receipt);
            let late = run_drain(&centre, &mut t_peer, "pair-1", 610)
                .await
                .unwrap();
            assert_eq!(late.outcomes.len(), 1);
            assert_eq!(late.outcomes[0].command_id, "cmd-rvx-lost");
            assert_eq!(late.outcomes[0].status, CommandStatus::Confirmed);
            assert_eq!(
                late.outcomes[0].held.as_deref(),
                Some("INSTALLATION_PAIR_REVOKED")
            );
            assert!(!late.outcomes[0].resent);
            assert!(late.outcomes[0].receipt.is_some());
            assert_eq!(t_peer.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-rvx-lost"
                )
                .await,
                1
            );

            let mut t_verify = FakeTransport::default();
            let verified = run_verify(&centre, &mut t_verify, "cmd-rvx-ok", 620)
                .await
                .unwrap();
            assert_eq!(verified.status, CommandStatus::Confirmed);
            assert_eq!(
                verified.held.as_deref(),
                Some("INSTALLATION_PAIR_REVOKED")
            );
            assert!(verified.receipt.is_some());
            assert_eq!(t_verify.sent.len(), 0);
            assert_eq!(t_verify.lookups, 0);

            let verified_lost = run_verify(&centre, &mut t_verify, "cmd-rvx-lost", 630)
                .await
                .unwrap();
            assert_eq!(verified_lost.status, CommandStatus::Confirmed);
            assert_eq!(
                verified_lost.held.as_deref(),
                Some("INSTALLATION_PAIR_REVOKED")
            );
            assert_eq!(t_verify.sent.len(), 0);
            assert_eq!(t_verify.lookups, 0);

            let mut t_new = FakeTransport::default();
            let denied = run_prepare(
                &centre,
                &mut t_new,
                cmd_input("cmd-rvx-new", "pair-1", 1500),
                640,
            )
            .await
            .unwrap_err();
            assert_eq!(code_of(&denied), "INSTALLATION_PAIR_REVOKED");
            assert_eq!(t_new.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                2
            );
            assert_eq!(
                count_all(&centre, "SELECT count(*) FROM installation_pair_command_receipts").await,
                2
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_callers WHERE command_id=$1",
                    "cmd-rvx-new"
                )
                .await,
                0
            );
        })
    });
}

#[test]
fn exit_detach_preserves_nested_field_exception_and_receipt_evidence() {
    with_two_databases(|centre, branch, _options, _name_a, _name_b| {
        Box::pin(async move {
            migrate(&centre).await;
            migrate(&branch).await;
            let active = seed_pos_pair(&centre, "pair-1").await;
            save_policies(
                &centre,
                vec![pos_policy("pair-1", "room_charge.amount.detail")],
                vec![FieldAccessGrant {
                    key: pos_key("room_charge.amount.detail"),
                    access: FieldAccess {
                        disposition: FieldDisposition::Ranged { min: 0, max: 100_000 },
                        can_read: true,
                        can_write: true,
                        can_export: true,
                    },
                }],
            )
            .await
            .unwrap();
            seed_field_tombstone(&centre, "room_charge.amount.detail", 450).await;
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_field_revocations \
                     WHERE pair_id=$1 AND scope='field'",
                    "pair-1"
                )
                .await,
                1
            );

            copy_pair_register(&centre, &branch, "pair-1").await;
            seed_field_tombstone(&branch, "room_charge.amount.detail", 450).await;
            let branch_pair = load_pair(&branch, "pair-1").await.unwrap();
            let branch_policies = load_policies(&branch, "pair-1").await;
            let branch_accesses = load_accesses(&branch, "pair-1").await;
            let branch_tombstones = load_tombstones(&branch, "pair-1").await;
            assert_eq!(branch_policies.len(), 3);
            assert_eq!(branch_accesses.len(), 3);
            assert_eq!(branch_tombstones.len(), 1);
            assert_eq!(
                branch_tombstones[0].scope,
                RevocationScope::Field {
                    key: pos_key("room_charge.amount.detail")
                }
            );
            admit_field_write_with_tombstones(
                &branch_pair,
                find_policy(&branch_policies, "room_charge.amount"),
                &branch_tombstones,
                find_access(&branch_accesses, "room_charge.amount"),
                1500,
                &revision(),
                700,
            )
            .unwrap();
            assert_eq!(
                admit_field_write_with_tombstones(
                    &branch_pair,
                    find_policy(&branch_policies, "room_charge.amount.detail"),
                    &branch_tombstones,
                    find_access(&branch_accesses, "room_charge.amount.detail"),
                    1500,
                    &revision(),
                    700,
                )
                .unwrap_err()
                .code,
                "FIELD_SHARING_REVOKED"
            );
            assert_eq!(
                decide_field_sharing_with_tombstones(
                    &branch_pair,
                    &branch_policies,
                    &branch_tombstones,
                    &pos_key("room_charge.amount.detail.raw"),
                    "charge",
                    &revision(),
                    700,
                )
                .unwrap_err()
                .code,
                "FIELD_SHARING_NOT_REGISTERED"
            );

            let mut t_ok = FakeTransport::default();
            let confirmed = run_prepare(
                &centre,
                &mut t_ok,
                nested_cmd("cmd-exit-nested-ok", "pair-1", "room_charge.amount", 1500),
                600,
            )
            .await
            .unwrap();
            assert_eq!(confirmed.status, CommandStatus::Confirmed);
            assert_eq!(
                confirmed.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(t_ok.sent.len(), 1);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                1
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-exit-nested-ok"
                )
                .await,
                1
            );

            let mut t_child = FakeTransport::default();
            let revoked_child = run_prepare(
                &centre,
                &mut t_child,
                nested_cmd(
                    "cmd-exit-nested-child",
                    "pair-1",
                    "room_charge.amount.detail",
                    1500,
                ),
                610,
            )
            .await
            .unwrap_err();
            assert_eq!(code_of(&revoked_child), "FIELD_SHARING_REVOKED");
            assert_eq!(t_child.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                1
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-exit-nested-child"
                )
                .await,
                0
            );

            let mut t_raw = FakeTransport::default();
            let unregistered = run_prepare(
                &centre,
                &mut t_raw,
                nested_cmd(
                    "cmd-exit-nested-raw",
                    "pair-1",
                    "room_charge.amount.detail.raw",
                    1500,
                ),
                620,
            )
            .await
            .unwrap_err();
            assert_eq!(code_of(&unregistered), "FIELD_SHARING_NOT_REGISTERED");
            assert_eq!(t_raw.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-exit-nested-raw"
                )
                .await,
                0
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_callers WHERE command_id=$1",
                    "cmd-exit-nested-raw"
                )
                .await,
                0
            );

            let centre_tombstones = load_tombstones(&centre, "pair-1").await;
            assert_eq!(centre_tombstones.len(), 1);
            assert_eq!(
                centre_tombstones[0].scope,
                RevocationScope::Field {
                    key: pos_key("room_charge.amount.detail")
                }
            );
            assert_eq!(centre_tombstones[0].field_version, Some(1));

            let blocked = run_detach(
                &centre,
                "pair-1",
                active.version,
                approval_for(&active),
                4000,
            )
            .await
            .unwrap_err();
            assert_eq!(code_of(&blocked), "DETACH_SUCCESSOR_PROOF_UNSUPPORTED");
            assert_eq!(
                load_pair(&centre, "pair-1").await.unwrap().state,
                PairState::Active
            );

            seed_proof(&centre, &active, 4000).await;
            let before_pair = load_pair(&centre, "pair-1").await.unwrap();
            assert_eq!(before_pair.agreement_ref, "agreement-1");
            assert_eq!(before_pair.version, active.version);
            let before_policies = load_policies(&centre, "pair-1").await;
            let before_accesses = load_accesses(&centre, "pair-1").await;
            let before_tombstones = load_tombstones(&centre, "pair-1").await;
            let mut stale = approval_for(&active);
            stale.grant_revision = "d".repeat(64);
            let stale_error = run_detach(&centre, "pair-1", active.version, stale, 4050)
                .await
                .unwrap_err();
            assert_eq!(code_of(&stale_error), "DETACH_APPROVAL_STALE");
            assert_eq!(load_pair(&centre, "pair-1").await.unwrap(), before_pair);
            assert_eq!(load_policies(&centre, "pair-1").await, before_policies);
            assert_eq!(load_accesses(&centre, "pair-1").await, before_accesses);
            assert_eq!(load_tombstones(&centre, "pair-1").await, before_tombstones);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_field_revocations \
                     WHERE pair_id=$1 AND scope='pair'",
                    "pair-1"
                )
                .await,
                0
            );
            assert_eq!(load_pair(&branch, "pair-1").await.unwrap(), branch_pair);
            assert_eq!(load_policies(&branch, "pair-1").await, branch_policies);
            assert_eq!(load_accesses(&branch, "pair-1").await, branch_accesses);
            assert_eq!(load_tombstones(&branch, "pair-1").await, branch_tombstones);

            let detached = run_detach(
                &centre,
                "pair-1",
                active.version,
                approval_for(&active),
                4100,
            )
            .await
            .unwrap();
            assert_eq!(detached.pair.state, PairState::Detached);
            assert_eq!(detached.pair.version, active.version + 1);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_field_revocations \
                     WHERE pair_id=$1 AND scope='pair'",
                    "pair-1"
                )
                .await,
                1
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_field_revocations \
                     WHERE pair_id=$1 AND scope='field'",
                    "pair-1"
                )
                .await,
                1
            );
            assert_eq!(
                count_all(
                    &centre,
                    "SELECT count(*) FROM installation_pair_field_revocations"
                )
                .await,
                2
            );
            let final_tombstones = load_tombstones(&centre, "pair-1").await;
            assert_eq!(final_tombstones.len(), 2);
            assert!(final_tombstones
                .iter()
                .any(|tombstone| tombstone.scope == RevocationScope::Pair));
            assert!(final_tombstones.iter().any(|tombstone| {
                tombstone.scope
                    == RevocationScope::Field {
                        key: pos_key("room_charge.amount.detail")
                    }
            }));

            let final_policies = load_policies(&centre, "pair-1").await;
            let final_ids: Vec<&str> = final_policies
                .iter()
                .map(|policy| policy.field_id.as_str())
                .collect();
            assert_eq!(
                final_ids,
                vec![
                    "room_charge.amount",
                    "room_charge.amount.detail",
                    "room_charge.locked"
                ]
            );
            let final_accesses = load_accesses(&centre, "pair-1").await;
            assert_eq!(final_accesses.len(), 3);
            let detached_pair = load_pair(&centre, "pair-1").await.unwrap();
            assert_eq!(
                admit_field_write(
                    &detached_pair,
                    find_policy(&final_policies, "room_charge.amount"),
                    find_access(&final_accesses, "room_charge.amount"),
                    1500,
                    &revision(),
                    4200
                )
                .unwrap_err()
                .code,
                "INSTALLATION_PAIR_DETACHED"
            );

            let mut t_after = FakeTransport::default();
            let denied_after = run_prepare(
                &centre,
                &mut t_after,
                nested_cmd("cmd-exit-nested-after", "pair-1", "room_charge.amount", 1500),
                4300,
            )
            .await
            .unwrap_err();
            assert_eq!(code_of(&denied_after), "INSTALLATION_PAIR_DETACHED");
            assert_eq!(t_after.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                1
            );
            assert_eq!(load_pair(&branch, "pair-1").await.unwrap(), branch_pair);
            assert_eq!(load_policies(&branch, "pair-1").await, branch_policies);
            assert_eq!(load_accesses(&branch, "pair-1").await, branch_accesses);
            assert_eq!(load_tombstones(&branch, "pair-1").await, branch_tombstones);
        })
    });
}

#[test]
fn exit_alive_fenced_peer_writes_and_replay_refused_without_merge() {
    with_two_databases(|centre, branch, _options, _name_a, _name_b| {
        Box::pin(async move {
            migrate(&centre).await;
            migrate(&branch).await;
            let active = seed_pos_pair(&centre, "pair-1").await;
            let peer_active = seed_pos_pair(&branch, "pair-1").await;
            assert_eq!(peer_active.state, PairState::Active);
            assert_eq!(peer_active.version, active.version);

            let mut t_centre_ok = FakeTransport::default();
            let centre_ok = run_prepare(
                &centre,
                &mut t_centre_ok,
                cmd_input("cmd-centre-ok", "pair-1", 1500),
                400,
            )
            .await
            .unwrap();
            assert_eq!(centre_ok.status, CommandStatus::Confirmed);

            let mut t_peer_queued = FakeTransport {
                lose_receipt: true,
                ..Default::default()
            };
            let peer_queued = run_prepare(
                &branch,
                &mut t_peer_queued,
                cmd_input("cmd-peer-queued", "pair-1", 1500),
                450,
            )
            .await
            .unwrap();
            assert_eq!(peer_queued.status, CommandStatus::AwaitingOutcome);
            assert!(peer_queued.receipt.is_none());
            assert_eq!(t_peer_queued.dest.len(), 1);
            save_binding(&branch, binding("cmd-peer-queued", "pair-1", 425)).await;

            let branch_intent = load_intent(&branch, "cmd-peer-queued").await.unwrap();
            save_intent(&centre, branch_intent.clone()).await;
            save_binding(
                &centre,
                load_binding(&branch, "cmd-peer-queued").await.unwrap(),
            )
            .await;
            assert_eq!(
                load_intent(&centre, "cmd-peer-queued").await.unwrap(),
                branch_intent
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                2
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-peer-queued"
                )
                .await,
                0
            );
            assert_eq!(
                count_all(&centre, "SELECT count(*) FROM installation_pair_command_receipts").await,
                1
            );

            let revoked = run_revoke(&centre, "pair-1", active.version, 500)
                .await
                .unwrap();
            assert_eq!(revoked.state, PairState::Revoked);
            assert_eq!(revoked.version, active.version + 1);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_field_revocations \
                     WHERE pair_id=$1 AND scope='pair'",
                    "pair-1"
                )
                .await,
                1
            );
            let fenced_peer = load_pair(&branch, "pair-1").await.unwrap();
            assert_eq!(fenced_peer.state, PairState::Active);
            assert_eq!(fenced_peer.version, peer_active.version);

            let mut t_peer_new = FakeTransport::default();
            let denied_new = run_prepare(
                &centre,
                &mut t_peer_new,
                cmd_input("cmd-peer-new", "pair-1", 1500),
                600,
            )
            .await
            .unwrap_err();
            assert_eq!(code_of(&denied_new), "INSTALLATION_PAIR_REVOKED");
            assert_eq!(t_peer_new.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                2
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-peer-new"
                )
                .await,
                0
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_callers WHERE command_id=$1",
                    "cmd-peer-new"
                )
                .await,
                0
            );

            let fenced_pair = load_pair(&centre, "pair-1").await.unwrap();
            let fenced_policies = load_policies(&centre, "pair-1").await;
            let fenced_accesses = load_accesses(&centre, "pair-1").await;
            let amount_policy = find_policy(&fenced_policies, "room_charge.amount");
            let amount_access = find_access(&fenced_accesses, "room_charge.amount");
            assert_eq!(
                admit_field_write(
                    &fenced_pair,
                    amount_policy,
                    amount_access,
                    1500,
                    &revision(),
                    610
                )
                .unwrap_err()
                .code,
                "INSTALLATION_PAIR_REVOKED"
            );
            assert_eq!(
                admit_field_read(&fenced_pair, amount_policy, amount_access, &revision(), 610)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_REVOKED"
            );
            assert_eq!(
                admit_field_export(&fenced_pair, amount_policy, amount_access, &revision(), 610)
                    .unwrap_err()
                    .code,
                "INSTALLATION_PAIR_REVOKED"
            );

            let mut t_drain = FakeTransport::default();
            let held_report = run_drain(&centre, &mut t_drain, "pair-1", 620)
                .await
                .unwrap();
            assert_eq!(held_report.outcomes.len(), 1);
            assert_eq!(held_report.outcomes[0].command_id, "cmd-peer-queued");
            assert_eq!(
                held_report.outcomes[0].status,
                CommandStatus::AwaitingOutcome
            );
            assert_eq!(
                held_report.outcomes[0].held.as_deref(),
                Some("INSTALLATION_PAIR_REVOKED")
            );
            assert!(!held_report.outcomes[0].resent);
            assert!(held_report.outcomes[0].receipt.is_none());
            assert_eq!(t_drain.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-peer-queued"
                )
                .await,
                0
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                2
            );

            let mut t_verify = FakeTransport::default();
            let held_verify = run_verify(&centre, &mut t_verify, "cmd-peer-queued", 630)
                .await
                .unwrap();
            assert_eq!(held_verify.status, CommandStatus::AwaitingOutcome);
            assert_eq!(
                held_verify.held.as_deref(),
                Some("INSTALLATION_PAIR_REVOKED")
            );
            assert!(held_verify.receipt.is_none());
            assert_eq!(t_verify.sent.len(), 0);
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-peer-queued"
                )
                .await,
                0
            );
            assert_eq!(
                count_all(&centre, "SELECT count(*) FROM installation_pair_command_receipts").await,
                1
            );

            let mut t_peer_late = FakeTransport::default();
            let peer_late = run_prepare(
                &branch,
                &mut t_peer_late,
                cmd_input("cmd-peer-late", "pair-1", 1500),
                700,
            )
            .await
            .unwrap();
            assert_eq!(peer_late.status, CommandStatus::Confirmed);
            assert_eq!(
                load_pair(&branch, "pair-1").await.unwrap().state,
                PairState::Active
            );
            assert!(load_intent(&centre, "cmd-peer-late").await.is_none());
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_commands WHERE pair_id=$1",
                    "pair-1"
                )
                .await,
                2
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-peer-late"
                )
                .await,
                0
            );
            assert_eq!(
                count_arg(
                    &centre,
                    "SELECT count(*) FROM installation_pair_command_callers WHERE command_id=$1",
                    "cmd-peer-late"
                )
                .await,
                0
            );
            assert_eq!(
                count_all(&centre, "SELECT count(*) FROM installation_pair_command_receipts").await,
                1
            );
            assert_eq!(
                count_arg(
                    &branch,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "cmd-peer-queued"
                )
                .await,
                0
            );
            assert_eq!(
                load_intent(&centre, "cmd-peer-queued").await.unwrap(),
                branch_intent
            );
        })
    });
}
