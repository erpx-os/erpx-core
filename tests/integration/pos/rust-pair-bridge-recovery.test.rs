#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;
use erpx_collaboration_server::public::pair_outcome_inbox::Actor;
use erpx_identity_access_server::public::field_sharing::{
    AppGrantBatch, AppGrantChange, CommandCallerBinding, CommandEnvelope, CommandInput,
    CommandReceipt, CommandStatus, CommandTransportOutcome, DecidePair, FieldAccess,
    FieldAccessGrant, FieldClass, FieldDisposition, FieldSharingError, FieldSharingKey,
    FieldSharingPolicy, InstallationId, PairCommandRepository, PairCommandTransport,
    PairDirection, PairFuture, PgFieldSharing, ProposePair,
    PublicationRegistry, PublishedField, ReceiptOutcome, SharingDisposition, SnapshotFreshness,
    TransportReply, apply_pair_app_grant_batch, decide_installation_pair,
    pair_app_grant_revision, prepare_and_send_pair_command, propose_installation_pair,
};
use erpx_identity_access_server::public::field_sharing_replay::QueuedReplayOutcome;
use erpx_identity_access_server::public::permission_catalog::{
    PermissionAvailability, PermissionCatalog, PermissionEdition, PermissionMetadata,
    PermissionNamespace,
};
use erpx_platform_composition::pair_command_transport::{
    DeniedPairCommandOwner, HttpPairCommandTransport, PairCommandBackend, PairCommandDestination,
    PairCommandOwner, PairInstallationIdentity, PairOwnerFuture, PairPeerDestination,
    pair_command_router,
};
use erpx_platform_composition::pair_inbox_bridge::{
    CaseScope, PairInboxBridge, sync_replay_outcome, sync_transport_outcome,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgUnitOfWork, TransactionOptions, load_migrations,
    migrate_database,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use std::collections::BTreeMap;
use std::sync::Arc;

fn revision() -> String {
    "a".repeat(64)
}

fn pair_id() -> RecordId {
    RecordId::new("pair-1").unwrap()
}

fn initiator_fingerprint() -> String {
    use sha2::Digest;
    sha2::Sha256::digest(&[0xdd; 32])
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn peer_fingerprint() -> String {
    use sha2::Digest;
    sha2::Sha256::digest(&[0xee; 32])
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn propose(stored_fingerprint: String) -> ProposePair {
    ProposePair {
        id: pair_id(),
        holding_id: HoldingId::new("holding-1").unwrap(),
        company_id: CompanyId::new("company-1").unwrap(),
        initiator_company_id: CompanyId::new("company-1").unwrap(),
        peer_company_id: CompanyId::new("company-1").unwrap(),
        initiator_installation_id: InstallationId::new("install-a").unwrap(),
        peer_installation_id: InstallationId::new("install-b").unwrap(),
        peer_fingerprint: stored_fingerprint.clone(),
        confirmed_fingerprint: stored_fingerprint,
        agreement_ref: "agreement-1".to_owned(),
        grant_revision: revision(),
        initiator_person_id: "person-initiator".to_owned(),
        initiator_user_id: UserId::new("user-initiator").unwrap(),
        proposed_at: 100,
        effective_at: None,
        expires_at: None,
    }
}

fn decide(stored_fingerprint: String) -> DecidePair {
    DecidePair {
        approver_person_id: "person-peer".to_owned(),
        approver_user_id: UserId::new("user-peer").unwrap(),
        peer_fingerprint: stored_fingerprint,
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

fn cmd_key() -> FieldSharingKey {
    FieldSharingKey {
        app_id: "pos".to_owned(),
        module_id: "pos".to_owned(),
        record_type: "room_charge".to_owned(),
        field_id: "room_charge.amount".to_owned(),
    }
}

fn source_registry() -> PublicationRegistry {
    PublicationRegistry {
        pair_id: pair_id(),
        company_id: CompanyId::new("company-1").unwrap(),
        source_installation_id: InstallationId::new("install-a").unwrap(),
        target_installation_id: InstallationId::new("install-b").unwrap(),
        grant_revision: revision(),
        freshness: SnapshotFreshness {
            source_installation_id: InstallationId::new("install-a").unwrap(),
            version: 1,
            captured_at: 200,
            fresh_until: i64::MAX / 2,
            digest: revision(),
        },
        fields: vec![PublishedField {
            key: cmd_key(),
            sharing: SharingDisposition::Shareable,
            purpose: "charge".to_owned(),
            kind: FieldClass::Normal,
            effective_at: 150,
        }],
    }
}

async fn migrate(pool: &DatabasePool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
}

async fn seed_pair(pool: &DatabasePool, stored_fingerprint: &str) {
    let stored = stored_fingerprint.to_owned();
    let proposed = stored.clone();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = propose(proposed.clone());
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                propose_installation_pair(&mut repository, input).await
            })
        })
        .await
        .unwrap();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = decide(stored.clone());
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                decide_installation_pair(&mut repository, "pair-1", &input, 200).await
            })
        })
        .await
        .unwrap();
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
    let policies = vec![FieldSharingPolicy {
        pair_id: pair_id(),
        app_id: "pos".to_owned(),
        module_id: "pos".to_owned(),
        record_type: "room_charge".to_owned(),
        field_id: "room_charge.amount".to_owned(),
        sharing: SharingDisposition::Shareable,
        purpose: "charge".to_owned(),
        approver_person_id: "person-peer".to_owned(),
        effective_at: 150,
        grant_revision: revision(),
        version: 1,
        field_class: Some(FieldClass::Normal),
        fresh_until: Some(i64::MAX / 2),
    }];
    let grants = vec![FieldAccessGrant {
        key: cmd_key(),
        access: FieldAccess {
            disposition: FieldDisposition::Ranged {
                min: 0,
                max: 100_000,
            },
            can_read: true,
            can_write: true,
            can_export: true,
        },
    }];
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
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

async fn seed_iam(pool: &DatabasePool) {
    sqlx::raw_sql(
        "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
         ('*','reviewer','Reviewer',true,1,'active'),\
         ('company-2','foreign_reviewer','Foreign reviewer',true,1,'active');\
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
         ('*','reviewer',1,'[]','[]','[\"holding\",\"branch\"]','system',0),\
         ('company-2','foreign_reviewer',1,'[]','[]','[\"holding\"]','system',0);\
         INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
         ('a-actor','user-actor','reviewer','[]','company-1',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('a-assignee','user-assignee','reviewer','[]','company-1',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
         ('a-foreign','user-foreign','foreign_reviewer','[]','company-2',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

fn who(user: &str, company: &str, assignment: &str, now: i64) -> Actor {
    Actor {
        user: UserId::new(user).unwrap(),
        company: CompanyId::new(company).unwrap(),
        assignment: AssignmentId::new(assignment).unwrap(),
        now,
    }
}

fn scope() -> CaseScope {
    CaseScope {
        branch_id: Some("branch-1".to_owned()),
        assignee: UserId::new("user-assignee").unwrap(),
    }
}

fn cmd_input(command_id: &str, amount: i64) -> CommandInput {
    CommandInput {
        command_id: command_id.to_owned(),
        pair_id: pair_id(),
        package_id: "pos".to_owned(),
        kind: "bridge_note".to_owned(),
        purpose: "charge".to_owned(),
        fields: vec![(cmd_key(), amount)],
        target: None,
    }
}

fn binding(command_id: &str, submitted_at: i64) -> CommandCallerBinding {
    CommandCallerBinding {
        command_id: command_id.to_owned(),
        pair_id: pair_id(),
        company_id: CompanyId::new("company-1").unwrap(),
        holding_id: HoldingId::new("holding-1").unwrap(),
        branch_id: RecordId::new("branch-1").unwrap(),
        user_id: UserId::new("user-actor").unwrap(),
        submitted_at,
    }
}

async fn seed_binding(pool: &DatabasePool, command_id: &str, submitted_at: i64) {
    let value = binding(command_id, submitted_at);
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let value = value.clone();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                repository.save_command_caller_binding(&value).await
            })
        })
        .await
        .unwrap();
}

fn source_identity() -> PairInstallationIdentity {
    PairInstallationIdentity {
        installation_id: "install-a".to_owned(),
        fingerprint: initiator_fingerprint(),
        public_key: "d".repeat(64),
    }
}

fn local_identity() -> PairInstallationIdentity {
    PairInstallationIdentity {
        installation_id: "install-b".to_owned(),
        fingerprint: peer_fingerprint(),
        public_key: "e".repeat(64),
    }
}

struct ConfirmOwner;

impl PairCommandOwner for ConfirmOwner {
    fn execute<'a>(&'a self, _envelope: &'a CommandEnvelope) -> PairOwnerFuture<'a> {
        Box::pin(async { (ReceiptOutcome::Confirmed, Some("bridge_receipt".to_owned())) })
    }
}

fn http_transport(port: u16, identity: PairInstallationIdentity) -> HttpPairCommandTransport {
    HttpPairCommandTransport::new(
        BTreeMap::from([("pair-1".to_owned(), format!("http://127.0.0.1:{port}"))]),
        Some(identity),
    )
    .with_source_registry(source_registry())
}

struct DropReply {
    inner: HttpPairCommandTransport,
    armed: bool,
}

impl PairCommandTransport for DropReply {
    type Error = FieldSharingError;

    fn send<'a>(
        &'a mut self,
        envelope: &'a CommandEnvelope,
    ) -> PairFuture<'a, TransportReply, Self::Error> {
        Box::pin(async move {
            let reply = self.inner.send(envelope).await;
            if self.armed {
                self.armed = false;
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "PAIR_TRANSPORT_UNAVAILABLE",
                    "The peer installation did not answer.",
                )
                .into());
            }
            reply
        })
    }

    fn lookup_receipt<'a>(
        &'a mut self,
        command_id: &'a str,
    ) -> PairFuture<'a, Option<CommandReceipt>, Self::Error> {
        self.inner.lookup_receipt(command_id)
    }
}

async fn serve(app: axum::Router) -> std::net::SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test server");
    let addr = listener.local_addr().expect("test server addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    addr
}

async fn run_prepare<T>(
    pool: &DatabasePool,
    transport: &mut T,
    input: CommandInput,
    now: i64,
) -> Result<CommandTransportOutcome, FieldSharingError>
where
    T: PairCommandTransport<Error = FieldSharingError> + Send + 'static,
{
    PgUnitOfWork::new(pool.clone())
        .run_with_context::<CommandTransportOutcome, BusinessError, T, _>(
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

async fn count(pool: &DatabasePool, sql: &'static str, id: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(sql)
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn text(pool: &DatabasePool, sql: &'static str, id: &str) -> String {
    sqlx::query_scalar::<_, String>(sql)
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

type Seen = Arc<std::sync::Mutex<Vec<String>>>;

async fn record(
    axum::extract::State(seen): axum::extract::State<Seen>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    seen.lock().unwrap().push(format!(
        "{} {}",
        request.method().as_str(),
        request.uri().path()
    ));
    next.run(request).await
}

fn seen_log(seen: &Seen) -> Vec<String> {
    seen.lock().unwrap().clone()
}

fn sender_backend(pool: &DatabasePool, port: u16, configured: bool) -> PairCommandBackend {
    let peers = if configured {
        BTreeMap::from([(
            "pair-1".to_owned(),
            PairPeerDestination::new(format!("http://127.0.0.1:{port}")),
        )])
    } else {
        BTreeMap::new()
    };
    PairCommandBackend::new(
        [("holding-1".to_owned(), pool.clone())],
        Arc::new(DeniedPairCommandOwner),
        Some(source_identity()),
        peers,
    )
    .with_source_registry(source_registry())
}

#[tokio::test]
async fn pair_bridge_recovers_lost_reply_after_restart_without_duplicates() {
    fixture::with_database(6, |pos| async move {
        fixture::with_database(6, |pms| async move {
            migrate(&pos).await;
            migrate(&pms).await;
            seed_pair(&pos, &peer_fingerprint()).await;
            seed_pair(&pms, &initiator_fingerprint()).await;
            seed_iam(&pos).await;
            let seen: Seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let dest = PairCommandBackend::new(
                [("holding-1".to_owned(), pms.clone())],
                Arc::new(ConfirmOwner),
                Some(local_identity()),
                BTreeMap::new(),
            );
            let destination: Arc<dyn PairCommandDestination> = Arc::new(dest);
            let app = pair_command_router(destination)
                .layer(axum::middleware::from_fn_with_state(seen.clone(), record));
            let addr = serve(app).await;
            let port = addr.port();
            let post = "POST /internal/installation-pairs/pair-1/commands".to_owned();
            let get1 =
                "GET /internal/installation-pairs/pair-1/commands/bridge-cmd-0001".to_owned();
            let receipts =
                "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1";
            let cases = "SELECT count(*) FROM pair_outcome_inbox_cases WHERE command_id=$1";
            let total = "SELECT count(*) FROM pair_outcome_inbox_cases WHERE company_id=$1";

            let mut dropping = DropReply {
                inner: http_transport(port, source_identity()),
                armed: true,
            };
            let lost = run_prepare(&pos, &mut dropping, cmd_input("bridge-cmd-0001", 1500), 300)
                .await
                .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome, "{lost:?}");
            assert!(lost.receipt.is_none());
            assert_eq!(count(&pos, receipts, "bridge-cmd-0001").await, 0);
            assert_eq!(count(&pms, receipts, "bridge-cmd-0001").await, 1);
            assert_eq!(seen_log(&seen), vec![post.clone()]);
            seed_binding(&pos, "bridge-cmd-0001", 300).await;
            assert_eq!(
                count(
                    &pos,
                    "SELECT count(*) FROM installation_pair_command_callers WHERE command_id=$1",
                    "bridge-cmd-0001",
                )
                .await,
                1
            );

            let opened = sync_transport_outcome(
                pos.clone(),
                &lost,
                &who("user-actor", "company-1", "a-actor", 1000),
                &scope(),
                1000,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(opened.command_id, "bridge-cmd-0001");
            assert_eq!(opened.company_id, "company-1");
            assert_eq!(opened.pair_id, "pair-1");
            assert_eq!(opened.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(opened.package_id, "pos");
            assert_eq!(opened.kind, "bridge_note");
            assert!(opened.payload.contains("1500"), "{}", opened.payload);
            assert_eq!(opened.sent_at, 300);
            assert_eq!(opened.latest_query_at, 1000);
            assert_eq!(opened.assignee, "user-assignee");
            assert_eq!(opened.status, "open");
            assert_eq!(opened.receipt_outcome, None);
            assert_eq!(count(&pos, cases, "bridge-cmd-0001").await, 1);

            let dead_port = {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                listener.local_addr().unwrap().port()
            };
            let restarted = PairInboxBridge::new(std::sync::Arc::new(sender_backend(
                &pos,
                dead_port,
                true,
            )));
            let still = restarted
                .verify_and_sync(
                    pos.clone(),
                    "pair-1",
                    "bridge-cmd-0001",
                    &who("user-actor", "company-1", "a-actor", 1100),
                    &scope(),
                    1100,
                )
                .await
                .unwrap();
            assert_eq!(still.status, CommandStatus::AwaitingOutcome, "{still:?}");
            assert_eq!(still.held, None, "{still:?}");
            let still_case = still.case.as_ref().unwrap();
            assert_eq!(still_case.latest_query_at, 1100);
            assert_eq!(still_case.receipt_outcome, None);
            assert_eq!(still_case.sent_at, 300);
            assert_eq!(count(&pos, cases, "bridge-cmd-0001").await, 1);
            assert_eq!(count(&pos, receipts, "bridge-cmd-0001").await, 0);
            assert_eq!(seen_log(&seen), vec![post.clone()]);

            let recovered = PairInboxBridge::new(std::sync::Arc::new(sender_backend(&pos, port, true)));
            let done = recovered
                .verify_and_sync(
                    pos.clone(),
                    "pair-1",
                    "bridge-cmd-0001",
                    &who("user-actor", "company-1", "a-actor", 1200),
                    &scope(),
                    1200,
                )
                .await
                .unwrap();
            assert_eq!(done.status, CommandStatus::Confirmed, "{done:?}");
            assert_eq!(done.held, None, "{done:?}");
            let done_case = done.case.as_ref().unwrap();
            assert_eq!(done_case.receipt_outcome.as_deref(), Some("confirmed"));
            assert_eq!(done_case.receipt_reason.as_deref(), Some("bridge_receipt"));
            let checked = count(
                &pos,
                "SELECT checked_at FROM installation_pair_command_receipts WHERE command_id=$1",
                "bridge-cmd-0001",
            )
            .await;
            assert_eq!(done_case.receipt_at, Some(checked));
            assert_eq!(done_case.latest_query_at, checked);
            assert_eq!(done_case.sent_at, 300);
            assert_eq!(count(&pos, cases, "bridge-cmd-0001").await, 1);
            assert_eq!(count(&pos, receipts, "bridge-cmd-0001").await, 1);
            assert_eq!(count(&pms, receipts, "bridge-cmd-0001").await, 1);
            assert_eq!(seen_log(&seen), vec![post.clone(), get1.clone()]);

            let again = PairInboxBridge::new(std::sync::Arc::new(sender_backend(&pos, port, true)));
            let dup = again
                .verify_and_sync(
                    pos.clone(),
                    "pair-1",
                    "bridge-cmd-0001",
                    &who("user-actor", "company-1", "a-actor", 1300),
                    &scope(),
                    1300,
                )
                .await
                .unwrap();
            assert_eq!(dup.status, CommandStatus::Confirmed, "{dup:?}");
            assert_eq!(dup.held, None, "{dup:?}");
            let dup_case = dup.case.as_ref().unwrap();
            assert_eq!(dup_case.receipt_at, Some(checked));
            assert_eq!(dup_case.latest_query_at, checked);
            assert_eq!(dup_case.receipt_reason.as_deref(), Some("bridge_receipt"));
            assert_eq!(count(&pos, cases, "bridge-cmd-0001").await, 1);
            assert_eq!(count(&pos, receipts, "bridge-cmd-0001").await, 1);
            assert_eq!(seen_log(&seen), vec![post.clone(), get1.clone()]);

            let forged = CommandTransportOutcome {
                command_id: "bridge-cmd-0001".to_owned(),
                status: CommandStatus::Confirmed,
                payload_hash: lost.payload_hash.clone(),
                receipt: Some(CommandReceipt {
                    command_id: "bridge-cmd-0001".to_owned(),
                    pair_id: pair_id(),
                    package_id: "pos".to_owned(),
                    kind: "bridge_note".to_owned(),
                    payload_hash: lost.payload_hash.clone(),
                    outcome: ReceiptOutcome::Confirmed,
                    reason: Some("different_reason".to_owned()),
                    recorded_at: 2000,
                    checked_at: 2000,
                }),
                held: None,
            };
            let clash = sync_transport_outcome(
                pos.clone(),
                &forged,
                &who("user-actor", "company-1", "a-actor", 1400),
                &scope(),
                1400,
            )
            .await
            .unwrap_err();
            assert_eq!(clash.kind, FailureKind::Conflict);
            assert_eq!(clash.code, "PAIR_OUTCOME_RECEIPT_CONFLICT");
            assert_eq!(count(&pos, cases, "bridge-cmd-0001").await, 1);
            assert_eq!(
                text(
                    &pos,
                    "SELECT receipt_reason FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0001",
                )
                .await,
                "bridge_receipt"
            );
            assert_eq!(seen_log(&seen), vec![post.clone(), get1.clone()]);

            let mut dropping2 = DropReply {
                inner: http_transport(port, source_identity()),
                armed: true,
            };
            let lost2 = run_prepare(
                &pos,
                &mut dropping2,
                cmd_input("bridge-cmd-0002", 2500),
                1500,
            )
            .await
            .unwrap();
            assert_eq!(lost2.status, CommandStatus::AwaitingOutcome, "{lost2:?}");
            assert_eq!(count(&pms, receipts, "bridge-cmd-0002").await, 1);
            assert_eq!(
                seen_log(&seen),
                vec![post.clone(), get1.clone(), post.clone()]
            );
            seed_binding(&pos, "bridge-cmd-0002", 1500).await;
            assert_eq!(
                count(
                    &pos,
                    "SELECT count(*) FROM installation_pair_command_callers WHERE command_id=$1",
                    "bridge-cmd-0002",
                )
                .await,
                1
            );

            let queued = QueuedReplayOutcome {
                command_id: "bridge-cmd-0002".to_owned(),
                status: CommandStatus::AwaitingOutcome,
                payload_hash: lost2.payload_hash.clone(),
                receipt: None,
                held: Some("PAIR_TRANSPORT_UNAVAILABLE".to_owned()),
                resent: false,
            };
            let second = sync_replay_outcome(
                pos.clone(),
                &queued,
                &who("user-actor", "company-1", "a-actor", 1600),
                &scope(),
                1600,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(second.command_id, "bridge-cmd-0002");
            assert_eq!(second.sent_at, 1500);
            assert_eq!(second.latest_query_at, 1600);
            assert!(second.payload.contains("2500"), "{}", second.payload);
            assert_ne!(second.payload, opened.payload);
            assert_eq!(second.receipt_outcome, None);
            assert_eq!(count(&pos, cases, "bridge-cmd-0002").await, 1);
            assert_eq!(count(&pos, total, "company-1").await, 2);

            let stale = CommandTransportOutcome {
                command_id: "bridge-cmd-0002".to_owned(),
                status: CommandStatus::Conflicted,
                payload_hash: lost2.payload_hash.clone(),
                receipt: Some(CommandReceipt {
                    command_id: "bridge-cmd-0002".to_owned(),
                    pair_id: pair_id(),
                    package_id: "pos".to_owned(),
                    kind: "bridge_note".to_owned(),
                    payload_hash: "c".repeat(64),
                    outcome: ReceiptOutcome::Confirmed,
                    reason: Some("stale_receipt".to_owned()),
                    recorded_at: 2100,
                    checked_at: 2100,
                }),
                held: None,
            };
            let conflicted = sync_transport_outcome(
                pos.clone(),
                &stale,
                &who("user-actor", "company-1", "a-actor", 1700),
                &scope(),
                1700,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(conflicted.receipt_outcome.as_deref(), Some("conflicted"));
            assert_eq!(conflicted.receipt_reason.as_deref(), Some("stale_receipt"));
            assert_eq!(conflicted.receipt_at, Some(2100));
            assert_eq!(conflicted.latest_query_at, 2100);
            assert_eq!(count(&pos, cases, "bridge-cmd-0002").await, 1);
            assert_eq!(count(&pos, total, "company-1").await, 2);
            assert_eq!(count(&pos, receipts, "bridge-cmd-0002").await, 0);
            assert_eq!(count(&pms, receipts, "bridge-cmd-0002").await, 1);
            assert_eq!(
                seen_log(&seen),
                vec![post.clone(), get1.clone(), post.clone()]
            );

            let mut dropping3 = DropReply {
                inner: http_transport(port, source_identity()),
                armed: true,
            };
            let lost3 = run_prepare(
                &pos,
                &mut dropping3,
                cmd_input("bridge-cmd-0003", 700),
                2200,
            )
            .await
            .unwrap();
            assert_eq!(lost3.status, CommandStatus::AwaitingOutcome, "{lost3:?}");
            assert_eq!(count(&pms, receipts, "bridge-cmd-0003").await, 1);
            assert_eq!(seen_log(&seen).len(), 4);
            seed_binding(&pos, "bridge-cmd-0003", 2200).await;
            assert_eq!(
                count(
                    &pos,
                    "SELECT count(*) FROM installation_pair_command_callers WHERE command_id=$1",
                    "bridge-cmd-0003",
                )
                .await,
                1
            );

            let denied = sync_transport_outcome(
                pos.clone(),
                &lost3,
                &who("user-foreign", "company-2", "a-foreign", 2300),
                &scope(),
                2300,
            )
            .await
            .unwrap_err();
            assert_eq!(denied.kind, FailureKind::Forbidden);
            assert_eq!(denied.code, "PAIR_INBOX_ACTOR_COMPANY_MISMATCH");
            assert_eq!(count(&pos, cases, "bridge-cmd-0003").await, 0);
            assert_eq!(count(&pos, receipts, "bridge-cmd-0003").await, 0);
            assert_eq!(count(&pos, total, "company-1").await, 2);
            assert_eq!(seen_log(&seen).len(), 4);

            let get_off =
                "GET /internal/installation-pairs/pair-1/commands/bridge-cmd-a0001off".to_owned();
            let mut dropping4 = DropReply {
                inner: http_transport(port, source_identity()),
                armed: true,
            };
            let lost4 = run_prepare(
                &pos,
                &mut dropping4,
                cmd_input("bridge-cmd-a0001off", 4242),
                2400,
            )
            .await
            .unwrap();
            assert_eq!(lost4.status, CommandStatus::AwaitingOutcome, "{lost4:?}");
            assert_eq!(count(&pos, receipts, "bridge-cmd-a0001off").await, 0);
            assert_eq!(count(&pms, receipts, "bridge-cmd-a0001off").await, 1);
            assert_eq!(seen_log(&seen).len(), 5);
            seed_binding(&pos, "bridge-cmd-a0001off", 2400).await;

            let pending = sync_transport_outcome(
                pos.clone(),
                &lost4,
                &who("user-actor", "company-1", "a-actor", 2500),
                &scope(),
                2500,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(pending.status, "open");
            assert_eq!(pending.receipt_outcome, None);
            assert_eq!(pending.sent_at, 2400);
            assert_eq!(pending.latest_query_at, 2500);
            assert!(pending.payload.contains("4242"), "{}", pending.payload);
            assert_eq!(count(&pos, cases, "bridge-cmd-a0001off").await, 1);
            assert_eq!(count(&pos, total, "company-1").await, 3);

            sqlx::query(
                "UPDATE installation_pair_command_receipts SET payload_hash=$2 WHERE command_id=$1",
            )
            .bind("bridge-cmd-a0001off")
            .bind("f".repeat(64))
            .execute(pms.raw())
            .await
            .unwrap();

            let bridge_off =
                PairInboxBridge::new(std::sync::Arc::new(sender_backend(&pos, port, true)));
            let held = bridge_off
                .verify_and_sync(
                    pos.clone(),
                    "pair-1",
                    "bridge-cmd-a0001off",
                    &who("user-actor", "company-1", "a-actor", 2600),
                    &scope(),
                    2600,
                )
                .await
                .unwrap();
            assert_eq!(held.status, CommandStatus::Conflicted, "{held:?}");
            assert_eq!(held.held, None, "{held:?}");
            let held_case = held.case.as_ref().unwrap();
            assert_eq!(held_case.status, "open");
            assert_eq!(held_case.receipt_outcome.as_deref(), Some("conflicted"));
            assert_eq!(held_case.receipt_reason.as_deref(), Some("bridge_receipt"));
            assert!(held_case.receipt_at.is_some());
            assert!(held_case.latest_query_at >= 2500);
            assert_eq!(held_case.sent_at, 2400);
            assert_eq!(count(&pos, cases, "bridge-cmd-a0001off").await, 1);
            assert_eq!(count(&pos, total, "company-1").await, 3);
            assert_eq!(count(&pos, receipts, "bridge-cmd-a0001off").await, 1);
            assert_eq!(
                text(
                    &pos,
                    "SELECT outcome FROM installation_pair_command_receipts WHERE command_id=$1",
                    "bridge-cmd-a0001off",
                )
                .await,
                "conflicted"
            );
            assert_eq!(count(&pms, receipts, "bridge-cmd-a0001off").await, 1);
            assert_eq!(
                seen_log(&seen),
                vec![
                    post.clone(),
                    get1.clone(),
                    post.clone(),
                    post.clone(),
                    post.clone(),
                    get_off.clone()
                ]
            );
        })
        .await
    })
    .await;
}
