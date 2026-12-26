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
use erpx_identity_access_server::public::field_sharing_replay::{
    QueuedReplayOutcome, QueuedReplayTrigger,
};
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

async fn opt_text(pool: &DatabasePool, sql: &'static str, id: &str) -> Option<String> {
    sqlx::query_scalar::<_, Option<String>>(sql)
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn opt_num(pool: &DatabasePool, sql: &'static str, id: &str) -> Option<i64> {
    sqlx::query_scalar::<_, Option<i64>>(sql)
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
            assert!(still.case.is_none(), "{still:?}");
            assert_eq!(
                count(
                    &pos,
                    "SELECT latest_query_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0001",
                )
                .await,
                1100
            );
            assert_eq!(
                opt_text(
                    &pos,
                    "SELECT receipt_outcome FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0001",
                )
                .await,
                None
            );
            assert_eq!(
                count(
                    &pos,
                    "SELECT sent_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0001",
                )
                .await,
                300
            );
            assert_eq!(count(&pos, cases, "bridge-cmd-0001").await, 1);
            assert_eq!(count(&pos, receipts, "bridge-cmd-0001").await, 0);
            assert_eq!(seen_log(&seen), vec![post.clone()]);

            let restarted_replay = PairInboxBridge::new(std::sync::Arc::new(sender_backend(
                &pos,
                dead_port,
                true,
            )));
            let (replay_report, replay_syncs) = restarted_replay
                .replay_and_sync(
                    pos.clone(),
                    "pair-1",
                    QueuedReplayTrigger::NetworkRecovered,
                    1150,
                    &who("user-actor", "company-1", "a-actor", 1150),
                    &scope(),
                )
                .await
                .unwrap();
            assert_eq!(
                replay_report.trigger,
                QueuedReplayTrigger::NetworkRecovered,
                "{replay_report:?}"
            );
            assert_eq!(replay_report.outcomes.len(), 1, "{replay_report:?}");
            let retried = &replay_report.outcomes[0];
            assert_eq!(retried.command_id, "bridge-cmd-0001");
            assert_eq!(
                retried.status,
                CommandStatus::AwaitingOutcome,
                "{retried:?}"
            );
            assert!(retried.receipt.is_none(), "{retried:?}");
            assert!(!retried.resent, "{retried:?}");
            assert!(
                retried
                    .held
                    .as_deref()
                    .is_some_and(|held| held.contains("PAIR_TRANSPORT_UNAVAILABLE")),
                "{retried:?}"
            );
            assert_eq!(replay_syncs.len(), 1, "{replay_syncs:?}");
            let retried_sync = &replay_syncs[0];
            assert_eq!(retried_sync.command_id, "bridge-cmd-0001");
            assert_eq!(
                retried_sync.status,
                CommandStatus::AwaitingOutcome,
                "{retried_sync:?}"
            );
            assert!(retried_sync.case.is_none(), "{retried_sync:?}");
            assert_eq!(
                text(
                    &pos,
                    "SELECT status FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0001",
                )
                .await,
                "open"
            );
            assert_eq!(
                opt_text(
                    &pos,
                    "SELECT receipt_outcome FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0001",
                )
                .await,
                None
            );
            assert_eq!(
                opt_num(
                    &pos,
                    "SELECT receipt_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0001",
                )
                .await,
                None
            );
            assert_eq!(
                count(
                    &pos,
                    "SELECT sent_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0001",
                )
                .await,
                300
            );
            let retried_query_at = count(
                &pos,
                "SELECT latest_query_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                "bridge-cmd-0001",
            )
            .await;
            assert!(retried_query_at >= 1150, "{retried_query_at}");
            let retried_payload = text(
                &pos,
                "SELECT payload FROM pair_outcome_inbox_cases WHERE command_id=$1",
                "bridge-cmd-0001",
            )
            .await;
            assert!(retried_payload.contains("1500"), "{retried_payload}");
            assert_eq!(count(&pos, cases, "bridge-cmd-0001").await, 1);
            assert_eq!(count(&pos, receipts, "bridge-cmd-0001").await, 0);
            assert_eq!(count(&pms, receipts, "bridge-cmd-0001").await, 1);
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
            assert!(dup.case.is_none(), "{dup:?}");
            assert_eq!(
                opt_num(
                    &pos,
                    "SELECT receipt_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0001",
                )
                .await,
                Some(checked)
            );
            assert_eq!(
                count(
                    &pos,
                    "SELECT latest_query_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0001",
                )
                .await,
                checked
            );
            assert_eq!(
                text(
                    &pos,
                    "SELECT receipt_reason FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0001",
                )
                .await,
                "bridge_receipt"
            );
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
                    recorded_at: checked + 1000,
                    checked_at: checked + 1000,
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
                    payload_hash: lost2.payload_hash.clone(),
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
                .unwrap_err();
            assert_eq!(held.kind, FailureKind::InvalidInput);
            assert_eq!(held.code, "PAIR_INBOX_OUTCOME_INVALID");
            assert_eq!(
                text(
                    &pos,
                    "SELECT status FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-a0001off",
                )
                .await,
                "open"
            );
            assert_eq!(
                opt_text(
                    &pos,
                    "SELECT receipt_outcome FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-a0001off",
                )
                .await,
                None
            );
            assert_eq!(
                opt_num(
                    &pos,
                    "SELECT receipt_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-a0001off",
                )
                .await,
                None
            );
            assert_eq!(
                count(
                    &pos,
                    "SELECT latest_query_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-a0001off",
                )
                .await,
                2500
            );
            assert_eq!(
                count(
                    &pos,
                    "SELECT sent_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-a0001off",
                )
                .await,
                2400
            );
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

            let pos_inner = pos.clone();
            let pms_inner = pms.clone();
            let seen_inner = seen.clone();
            let post_inner = post.clone();
            let port_inner = port;
            let receipts_inner = receipts;
            let cases_inner = cases;
            let total_inner = total;
            fixture::with_database(6, move |unknown| async move {
                let pos = pos_inner;
                let pms = pms_inner;
                let seen = seen_inner;
                let post = post_inner;
                let port = port_inner;
                let receipts = receipts_inner;
                let cases = cases_inner;
                let total = total_inner;
                migrate(&unknown).await;
                seed_pair(&unknown, &initiator_fingerprint()).await;
                let get_nf =
                    "GET /internal/installation-pairs/pair-1/commands/bridge-cmd-0004".to_owned();
                let unknown_seen: Seen = Arc::new(std::sync::Mutex::new(Vec::new()));
                let unknown_dest: Arc<dyn PairCommandDestination> =
                    Arc::new(PairCommandBackend::new(
                        [("holding-1".to_owned(), unknown.clone())],
                        Arc::new(ConfirmOwner),
                        Some(local_identity()),
                        BTreeMap::new(),
                    ));
                let unknown_app = pair_command_router(unknown_dest).layer(
                    axum::middleware::from_fn_with_state(unknown_seen.clone(), record),
                );
                let unknown_addr = serve(unknown_app).await;
                let unknown_port = unknown_addr.port();

                let mut dropping_nf = DropReply {
                    inner: http_transport(port, source_identity()),
                    armed: true,
                };
                let lost_nf = run_prepare(
                    &pos,
                    &mut dropping_nf,
                    cmd_input("bridge-cmd-0004", 9100),
                    2700,
                )
                .await
                .unwrap();
                assert_eq!(
                    lost_nf.status,
                    CommandStatus::AwaitingOutcome,
                    "{lost_nf:?}"
                );
                assert!(lost_nf.receipt.is_none());
                assert_eq!(count(&pos, receipts, "bridge-cmd-0004").await, 0);
                assert_eq!(count(&pms, receipts, "bridge-cmd-0004").await, 1);
                assert_eq!(count(&unknown, receipts, "bridge-cmd-0004").await, 0);
                assert_eq!(seen_log(&seen).len(), 7);
                assert!(seen_log(&unknown_seen).is_empty());
                seed_binding(&pos, "bridge-cmd-0004", 2700).await;

                let pending_nf = sync_transport_outcome(
                    pos.clone(),
                    &lost_nf,
                    &who("user-actor", "company-1", "a-actor", 2800),
                    &scope(),
                    2800,
                )
                .await
                .unwrap()
                .unwrap();
                assert_eq!(pending_nf.status, "open");
                assert_eq!(pending_nf.receipt_outcome, None);
                assert_eq!(pending_nf.sent_at, 2700);
                assert_eq!(pending_nf.latest_query_at, 2800);
                assert!(pending_nf.payload.contains("9100"), "{}", pending_nf.payload);
                assert_eq!(count(&pos, cases, "bridge-cmd-0004").await, 1);
                assert_eq!(count(&pos, total, "company-1").await, 4);

                let bridge_unknown = PairInboxBridge::new(std::sync::Arc::new(sender_backend(
                    &pos,
                    unknown_port,
                    true,
                )));
                let not_known = bridge_unknown
                    .verify_and_sync(
                        pos.clone(),
                        "pair-1",
                        "bridge-cmd-0004",
                        &who("user-actor", "company-1", "a-actor", 2900),
                        &scope(),
                        2900,
                    )
                    .await
                    .unwrap();
                assert_eq!(
                    not_known.status,
                    CommandStatus::AwaitingOutcome,
                    "{not_known:?}"
                );
                assert_eq!(not_known.held, None, "{not_known:?}");
                assert!(not_known.case.is_none(), "{not_known:?}");
                assert_eq!(
                    text(
                        &pos,
                        "SELECT status FROM pair_outcome_inbox_cases WHERE command_id=$1",
                        "bridge-cmd-0004",
                    )
                    .await,
                    "open"
                );
                assert_eq!(
                    opt_text(
                        &pos,
                        "SELECT receipt_outcome FROM pair_outcome_inbox_cases WHERE command_id=$1",
                        "bridge-cmd-0004",
                    )
                    .await,
                    None
                );
                assert_eq!(
                    opt_num(
                        &pos,
                        "SELECT receipt_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                        "bridge-cmd-0004",
                    )
                    .await,
                    None
                );
                assert_eq!(
                    count(
                        &pos,
                        "SELECT sent_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                        "bridge-cmd-0004",
                    )
                    .await,
                    2700
                );
                assert_eq!(
                    count(
                        &pos,
                        "SELECT latest_query_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                        "bridge-cmd-0004",
                    )
                    .await,
                    2900
                );
                let nf_payload = text(
                    &pos,
                    "SELECT payload FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0004",
                )
                .await;
                assert!(nf_payload.contains("9100"), "{nf_payload}");
                assert_eq!(count(&pos, cases, "bridge-cmd-0004").await, 1);
                assert_eq!(count(&pos, receipts, "bridge-cmd-0004").await, 0);
                assert_eq!(count(&pms, receipts, "bridge-cmd-0004").await, 1);
                assert_eq!(count(&unknown, receipts, "bridge-cmd-0004").await, 0);
                assert_eq!(seen_log(&seen).len(), 7);
                assert_eq!(seen_log(&unknown_seen), vec![get_nf.clone()]);

                let bridge_real =
                    PairInboxBridge::new(std::sync::Arc::new(sender_backend(&pos, port, true)));
                let done_nf = bridge_real
                    .verify_and_sync(
                        pos.clone(),
                        "pair-1",
                        "bridge-cmd-0004",
                        &who("user-actor", "company-1", "a-actor", 3000),
                        &scope(),
                        3000,
                    )
                    .await
                    .unwrap();
                assert_eq!(done_nf.status, CommandStatus::Confirmed, "{done_nf:?}");
                assert_eq!(done_nf.held, None, "{done_nf:?}");
                let nf_done_case = done_nf.case.as_ref().unwrap();
                assert_eq!(
                    nf_done_case.receipt_outcome.as_deref(),
                    Some("confirmed")
                );
                assert_eq!(
                    nf_done_case.receipt_reason.as_deref(),
                    Some("bridge_receipt")
                );
                let checked_nf = count(
                    &pos,
                    "SELECT checked_at FROM installation_pair_command_receipts WHERE command_id=$1",
                    "bridge-cmd-0004",
                )
                .await;
                assert_eq!(nf_done_case.receipt_at, Some(checked_nf));
                assert_eq!(nf_done_case.latest_query_at, checked_nf);
                assert_eq!(nf_done_case.sent_at, 2700);
                assert_eq!(count(&pos, cases, "bridge-cmd-0004").await, 1);
                assert_eq!(count(&pos, total, "company-1").await, 4);
                assert_eq!(count(&pos, receipts, "bridge-cmd-0004").await, 1);
                assert_eq!(count(&pms, receipts, "bridge-cmd-0004").await, 1);
                assert_eq!(count(&unknown, receipts, "bridge-cmd-0004").await, 0);
                assert_eq!(seen_log(&unknown_seen), vec![get_nf.clone()]);
                assert_eq!(
                    seen_log(&seen),
                    vec![
                        post.clone(),
                        get1.clone(),
                        post.clone(),
                        post.clone(),
                        post.clone(),
                        get_off.clone(),
                        post.clone(),
                        get_nf.clone()
                    ]
                );
            })
            .await;

            let get_late =
                "GET /internal/installation-pairs/pair-1/commands/bridge-cmd-0005".to_owned();
            let mut dropping_late = DropReply {
                inner: http_transport(port, source_identity()),
                armed: true,
            };
            let lost_late = run_prepare(
                &pos,
                &mut dropping_late,
                cmd_input("bridge-cmd-0005", 3100),
                3100,
            )
            .await
            .unwrap();
            assert_eq!(lost_late.status, CommandStatus::AwaitingOutcome, "{lost_late:?}");
            assert!(lost_late.receipt.is_none());
            assert_eq!(count(&pos, receipts, "bridge-cmd-0005").await, 0);
            assert_eq!(count(&pms, receipts, "bridge-cmd-0005").await, 1);
            assert_eq!(seen_log(&seen).len(), 9);
            assert_eq!(seen_log(&seen).last(), Some(&post));
            seed_binding(&pos, "bridge-cmd-0005", 3100).await;
            assert_eq!(
                count(
                    &pos,
                    "SELECT count(*) FROM installation_pair_command_callers WHERE command_id=$1",
                    "bridge-cmd-0005",
                )
                .await,
                1
            );

            let pending_late = sync_transport_outcome(
                pos.clone(),
                &lost_late,
                &who("user-actor", "company-1", "a-actor", 3200),
                &scope(),
                3200,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(pending_late.status, "open");
            assert_eq!(pending_late.receipt_outcome, None);
            assert_eq!(pending_late.sent_at, 3100);
            assert_eq!(pending_late.latest_query_at, 3200);
            assert_eq!(pending_late.branch_id.as_deref(), Some("branch-1"));
            assert_eq!(pending_late.assignee, "user-assignee");
            assert_eq!(pending_late.package_id, "pos");
            assert!(pending_late.payload.contains("3100"), "{}", pending_late.payload);
            assert!(
                pending_late.payload.contains("room_charge"),
                "{}",
                pending_late.payload
            );
            assert_eq!(count(&pos, cases, "bridge-cmd-0005").await, 1);
            assert_eq!(count(&pos, total, "company-1").await, 5);

            let late_ack = CommandTransportOutcome {
                command_id: "bridge-cmd-0005".to_owned(),
                status: CommandStatus::Confirmed,
                payload_hash: lost_late.payload_hash.clone(),
                receipt: Some(CommandReceipt {
                    command_id: "bridge-cmd-0005".to_owned(),
                    pair_id: pair_id(),
                    package_id: "pos".to_owned(),
                    kind: "bridge_note".to_owned(),
                    payload_hash: lost_late.payload_hash.clone(),
                    outcome: ReceiptOutcome::Confirmed,
                    reason: Some("bridge_receipt".to_owned()),
                    recorded_at: 3300,
                    checked_at: 3300,
                }),
                held: None,
            };
            let late_denied = sync_transport_outcome(
                pos.clone(),
                &late_ack,
                &who("user-foreign", "company-2", "a-foreign", 3300),
                &scope(),
                3300,
            )
            .await
            .unwrap_err();
            assert_eq!(late_denied.kind, FailureKind::Forbidden);
            assert_eq!(late_denied.code, "PAIR_INBOX_ACTOR_COMPANY_MISMATCH");
            assert_eq!(
                text(
                    &pos,
                    "SELECT status FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0005",
                )
                .await,
                "open"
            );
            assert_eq!(
                opt_text(
                    &pos,
                    "SELECT receipt_outcome FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0005",
                )
                .await,
                None
            );
            assert_eq!(
                opt_num(
                    &pos,
                    "SELECT receipt_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0005",
                )
                .await,
                None
            );
            assert_eq!(
                count(
                    &pos,
                    "SELECT latest_query_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0005",
                )
                .await,
                3200
            );
            assert_eq!(
                count(
                    &pos,
                    "SELECT sent_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0005",
                )
                .await,
                3100
            );
            let late_payload = text(
                &pos,
                "SELECT payload FROM pair_outcome_inbox_cases WHERE command_id=$1",
                "bridge-cmd-0005",
            )
            .await;
            assert!(late_payload.contains("3100"), "{late_payload}");
            assert_eq!(count(&pos, cases, "bridge-cmd-0005").await, 1);
            assert_eq!(count(&pos, total, "company-1").await, 5);
            assert_eq!(count(&pos, receipts, "bridge-cmd-0005").await, 0);
            assert_eq!(count(&pms, receipts, "bridge-cmd-0005").await, 1);
            assert_eq!(seen_log(&seen).len(), 9);

            let recovered_late = PairInboxBridge::new(std::sync::Arc::new(sender_backend(
                &pos, port, true,
            )));
            let done_late = recovered_late
                .verify_and_sync(
                    pos.clone(),
                    "pair-1",
                    "bridge-cmd-0005",
                    &who("user-actor", "company-1", "a-actor", 3400),
                    &scope(),
                    3400,
                )
                .await
                .unwrap();
            assert_eq!(done_late.status, CommandStatus::Confirmed, "{done_late:?}");
            assert_eq!(done_late.held, None, "{done_late:?}");
            let late_done_case = done_late.case.as_ref().unwrap();
            assert_eq!(late_done_case.receipt_outcome.as_deref(), Some("confirmed"));
            assert_eq!(
                late_done_case.receipt_reason.as_deref(),
                Some("bridge_receipt")
            );
            let checked_late = count(
                &pos,
                "SELECT checked_at FROM installation_pair_command_receipts WHERE command_id=$1",
                "bridge-cmd-0005",
            )
            .await;
            assert_eq!(late_done_case.receipt_at, Some(checked_late));
            assert_eq!(late_done_case.latest_query_at, checked_late);
            assert_eq!(late_done_case.sent_at, 3100);
            assert_eq!(count(&pos, cases, "bridge-cmd-0005").await, 1);
            assert_eq!(count(&pos, total, "company-1").await, 5);
            assert_eq!(count(&pos, receipts, "bridge-cmd-0005").await, 1);
            assert_eq!(count(&pms, receipts, "bridge-cmd-0005").await, 1);
            assert_eq!(seen_log(&seen).len(), 10);
            assert_eq!(seen_log(&seen).last(), Some(&get_late));
            assert_eq!(
                seen_log(&seen)
                    .iter()
                    .filter(|entry| *entry == &post)
                    .count(),
                6
            );

            let again_late = PairInboxBridge::new(std::sync::Arc::new(sender_backend(
                &pos, port, true,
            )));
            let dup_late = again_late
                .verify_and_sync(
                    pos.clone(),
                    "pair-1",
                    "bridge-cmd-0005",
                    &who("user-actor", "company-1", "a-actor", 3500),
                    &scope(),
                    3500,
                )
                .await
                .unwrap();
            assert_eq!(dup_late.status, CommandStatus::Confirmed, "{dup_late:?}");
            assert_eq!(dup_late.held, None, "{dup_late:?}");
            assert!(dup_late.case.is_none(), "{dup_late:?}");
            assert_eq!(
                opt_num(
                    &pos,
                    "SELECT receipt_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0005",
                )
                .await,
                Some(checked_late)
            );
            assert_eq!(
                count(
                    &pos,
                    "SELECT latest_query_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0005",
                )
                .await,
                checked_late
            );
            assert_eq!(count(&pos, cases, "bridge-cmd-0005").await, 1);
            assert_eq!(count(&pos, receipts, "bridge-cmd-0005").await, 1);
            assert_eq!(count(&pms, receipts, "bridge-cmd-0005").await, 1);
            assert_eq!(seen_log(&seen).len(), 10);

            let drain_pms = pms.clone();
            let drain_seen = seen.clone();
            let drain_post = post.clone();
            let drain_port = port;
            let drain_receipts = receipts;
            let drain_cases = cases;
            let drain_total = total;
            fixture::with_database(6, move |drain_db| async move {
                let pms = drain_pms;
                let seen = drain_seen;
                let post = drain_post;
                let port = drain_port;
                let receipts = drain_receipts;
                let cases = drain_cases;
                let total = drain_total;
                migrate(&drain_db).await;
                seed_pair(&drain_db, &peer_fingerprint()).await;
                seed_iam(&drain_db).await;

                let mut dropping_drain = DropReply {
                    inner: http_transport(port, source_identity()),
                    armed: true,
                };
                let lost_drain = run_prepare(
                    &drain_db,
                    &mut dropping_drain,
                    cmd_input("bridge-cmd-0006", 6100),
                    3600,
                )
                .await
                .unwrap();
                assert_eq!(
                    lost_drain.status,
                    CommandStatus::AwaitingOutcome,
                    "{lost_drain:?}"
                );
                assert!(lost_drain.receipt.is_none());
                assert_eq!(count(&drain_db, receipts, "bridge-cmd-0006").await, 0);
                assert_eq!(count(&pms, receipts, "bridge-cmd-0006").await, 1);
                assert_eq!(seen_log(&seen).len(), 11);
                assert_eq!(seen_log(&seen).last(), Some(&post));
                seed_binding(&drain_db, "bridge-cmd-0006", 3600).await;
                let case_table: Option<String> = sqlx::query_scalar(
                    "SELECT to_regclass('pair_outcome_inbox_cases')::text",
                )
                .fetch_one(drain_db.raw())
                .await
                .unwrap();
                let before_cases = if case_table.is_some() {
                    count(&drain_db, cases, "bridge-cmd-0006").await
                } else {
                    0
                };
                assert_eq!(before_cases, 0);
                let before_total = if case_table.is_some() {
                    count(&drain_db, total, "company-1").await
                } else {
                    0
                };
                assert_eq!(before_total, 0);

                let dead_port = {
                    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                    listener.local_addr().unwrap().port()
                };
                let drainer = PairInboxBridge::new(std::sync::Arc::new(sender_backend(
                    &drain_db,
                    dead_port,
                    true,
                )));
                let (drain_report, drain_syncs) = drainer
                    .replay_and_sync(
                        drain_db.clone(),
                        "pair-1",
                        QueuedReplayTrigger::NetworkRecovered,
                        3700,
                        &who("user-actor", "company-1", "a-actor", 3700),
                        &scope(),
                    )
                    .await
                    .unwrap();
                assert_eq!(
                    drain_report.trigger,
                    QueuedReplayTrigger::NetworkRecovered,
                    "{drain_report:?}"
                );
                assert_eq!(drain_report.outcomes.len(), 1, "{drain_report:?}");
                let drained = &drain_report.outcomes[0];
                assert_eq!(drained.command_id, "bridge-cmd-0006");
                assert_eq!(
                    drained.status,
                    CommandStatus::AwaitingOutcome,
                    "{drained:?}"
                );
                assert!(drained.receipt.is_none(), "{drained:?}");
                assert!(!drained.resent, "{drained:?}");
                assert!(
                    drained
                        .held
                        .as_deref()
                        .is_some_and(|held| held.contains("PAIR_TRANSPORT_UNAVAILABLE")),
                    "{drained:?}"
                );
                assert_eq!(drain_syncs.len(), 1, "{drain_syncs:?}");
                assert_eq!(drain_syncs[0].command_id, "bridge-cmd-0006");
                assert_eq!(
                    drain_syncs[0].status,
                    CommandStatus::AwaitingOutcome,
                    "{drain_syncs:?}"
                );
                assert!(drain_syncs[0].case.is_none(), "{drain_syncs:?}");
                assert_eq!(count(&drain_db, cases, "bridge-cmd-0006").await, 1);
                assert_eq!(
                    count(
                        &drain_db,
                        "SELECT sent_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                        "bridge-cmd-0006",
                    )
                    .await,
                    3600
                );
                let drained_query_at = count(
                    &drain_db,
                    "SELECT latest_query_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0006",
                )
                .await;
                assert!(drained_query_at >= 3700, "{drained_query_at}");
                assert_eq!(
                    text(
                        &drain_db,
                        "SELECT status FROM pair_outcome_inbox_cases WHERE command_id=$1",
                        "bridge-cmd-0006",
                    )
                    .await,
                    "open"
                );
                assert_eq!(
                    opt_text(
                        &drain_db,
                        "SELECT receipt_outcome FROM pair_outcome_inbox_cases WHERE command_id=$1",
                        "bridge-cmd-0006",
                    )
                    .await,
                    None
                );
                let drained_payload = text(
                    &drain_db,
                    "SELECT payload FROM pair_outcome_inbox_cases WHERE command_id=$1",
                    "bridge-cmd-0006",
                )
                .await;
                assert!(drained_payload.contains("6100"), "{drained_payload}");
                assert_eq!(count(&drain_db, total, "company-1").await, 1);
                assert_eq!(count(&drain_db, receipts, "bridge-cmd-0006").await, 0);

                let drainer2 = PairInboxBridge::new(std::sync::Arc::new(sender_backend(
                    &drain_db,
                    dead_port,
                    true,
                )));
                let (drain_report2, drain_syncs2) = drainer2
                    .replay_and_sync(
                        drain_db.clone(),
                        "pair-1",
                        QueuedReplayTrigger::NetworkRecovered,
                        3800,
                        &who("user-actor", "company-1", "a-actor", 3800),
                        &scope(),
                    )
                    .await
                    .unwrap();
                assert_eq!(drain_report2.outcomes.len(), 1, "{drain_report2:?}");
                assert_eq!(drain_report2.outcomes[0].command_id, "bridge-cmd-0006");
                assert_eq!(
                    drain_report2.outcomes[0].status,
                    CommandStatus::AwaitingOutcome,
                    "{drain_report2:?}"
                );
                assert_eq!(drain_syncs2.len(), 1, "{drain_syncs2:?}");
                assert!(drain_syncs2[0].case.is_none(), "{drain_syncs2:?}");
                assert_eq!(count(&drain_db, cases, "bridge-cmd-0006").await, 1);
                assert_eq!(count(&drain_db, total, "company-1").await, 1);
                assert_eq!(count(&drain_db, receipts, "bridge-cmd-0006").await, 0);
                assert_eq!(
                    count(
                        &drain_db,
                        "SELECT latest_query_at FROM pair_outcome_inbox_cases WHERE command_id=$1",
                        "bridge-cmd-0006",
                    )
                    .await,
                    drained_query_at
                );
            })
            .await;
        })
        .await
    })
    .await;
}
