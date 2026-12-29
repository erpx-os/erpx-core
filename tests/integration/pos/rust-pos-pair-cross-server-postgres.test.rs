#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_identity_access_server::public::field_sharing::{
    AppGrantBatch, AppGrantChange, CommandCallerBinding, CommandEnvelope, CommandInput,
    CommandStatus, CommandTarget, CommandTransportOutcome, DecidePair, FieldAccess,
    FieldAccessGrant, FieldClass, FieldDisposition, FieldSharingAuthoritativeSource,
    FieldSharingError, FieldSharingKey, FieldSharingPolicy, InstallationId, PairCommandRepository,
    PairCommandTransport, PairDirection, PairFuture, PgFieldSharing, ProjectedField,
    PublicationRegistry, PublishedField, ProposePair, QueuedReplayTrigger, ReceiptOutcome,
    RestoreBarrierReceipt, RestoreBarrierRequest, SharingDisposition, SnapshotFreshness,
    TransportReply, apply_pair_app_grant_batch, command_payload_hash_targeted,
    decide_installation_pair, pair_app_grant_revision, prepare_and_send_pair_command,
    propose_installation_pair, reapply_pending_revocations_after_restore,
    reconcile_queued_pair_commands, require_restored_state_current, revoke_installation_pair,
    verify_pair_command,
};
use erpx_identity_access_server::public::permission_catalog::{
    PermissionAvailability, PermissionCatalog, PermissionEdition, PermissionMetadata,
    PermissionNamespace,
};
use erpx_platform_composition::pair_command_transport::{
    DeniedPairCommandOwner, HttpPairCommandTransport, PairCommandBackend, PairCommandDestination,
    PairEnvelopeSealant, PairInstallationIdentity, PairPeerDestination, pair_command_router,
};
use erpx_platform_composition::pair_pms_owner::{PmsPairCommandOwner, PmsPairTenant};
use erpx_platform_composition::pair_pos_submit::{
    PosPairSubmitAuthority, PosRoomChargeSubmitRequest, submit_pos_room_charge,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgUnitOfWork, TransactionOptions, load_migrations,
    migrate_database,
};
use erpx_identity_access_server::public::workflow_access::WorkflowOfflineGrant;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use erpx_pms_server::public::guest_account::PmsGuestAccountActor;
use erpx_pms_server::public::room_board::PmsBoardActor;
use serde_json::json;
use sqlx::Connection as _;
use std::collections::BTreeMap;
use std::sync::Arc;

fn revision() -> String {
    "a".repeat(64)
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
        peer_fingerprint: "b".repeat(64),
        confirmed_fingerprint: "b".repeat(64),
        agreement_ref: "agreement-1".to_owned(),
        grant_revision: revision(),
        initiator_person_id: "person-initiator".to_owned(),
        initiator_user_id: UserId::new("user-initiator").unwrap(),
        proposed_at: 100,
        effective_at: None,
        expires_at: None,
    }
}

fn decide() -> DecidePair {
    DecidePair {
        approver_person_id: "person-peer".to_owned(),
        approver_user_id: UserId::new("user-peer").unwrap(),
        peer_fingerprint: "b".repeat(64),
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

fn config() -> String {
    json!({
        "country": "TH", "currency": "THB", "minorUnit": 2, "timezone": "Asia/Bangkok",
        "checkIn": "14:00", "checkOut": "12:00", "cancellationPolicy": "",
        "chartId": "chart",
        "accounts": {
            "cash": "cash", "bank": "bank", "edc": "edc", "receivable": "receivable",
            "advance": "advance", "deposit": "deposit", "revenue": "revenue",
            "service": "service", "tax": "tax", "prepaidTax": "prepaidTax",
            "inventory": "inventory", "consumption": "consumption",
            "commission": "commission", "cashDifference": "cashDifference"
        },
        "taxBps": 700, "serviceBps": 1000, "taxInclusive": false, "advanceTax": true,
        "preparedBy": "maker", "approvedBy": "reviewer", "revision": 1
    })
    .to_string()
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

async fn seed_pair(pool: &DatabasePool) {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = propose();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                propose_installation_pair(&mut repository, input).await
            })
        })
        .await
        .unwrap();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = decide();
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

async fn seed_pms(pool: &DatabasePool) {
    sqlx::query(
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('property-1','company-1','north','Hotel property-1','2026-11-04','open',$1,1,'maker',1)",
    )
    .bind(config())
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES('account-1','property-1','guest_account',$1,1,1)",
    )
    .bind(
        json!({
            "guestId": "guest-1", "reservationId": "reservation-1", "name": "Bill account-1",
            "partyId": "", "state": "open", "due": 0, "advance": 0,
            "advanceTax": 0, "deposit": 0, "invoiceId": ""
        })
        .to_string(),
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn seed_stays(pool: &DatabasePool) {
    for stay_id in ["stay-1", "stay-2"] {
        sqlx::query(
            "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES($1,'property-1','stay',$2,1,1)",
        )
        .bind(stay_id)
        .bind(
            json!({
                "guestAccountId": "account-1", "state": "in_house"
            })
            .to_string(),
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }
}

fn actor() -> PmsGuestAccountActor {
    PmsGuestAccountActor {
        board: PmsBoardActor {
            user_id: "user".into(),
            company_id: "company-1".into(),
            branch_id: Some("north".into()),
            department_id: None,
            permissions: vec![
                "pms.read".into(),
                "pms.cashier".into(),
                "pms.charge.import_pos".into(),
            ],
            modules: vec!["pms".into()],
            expires_at: 9_007_199_254_740_991,
        },
        person_user_ids: vec!["user".into()],
        assignment_id: "assignment-1".into(),
        role: "cashier".into(),
        revision: 1,
        assignment_version: 1,
    }
}

fn owner(pool: &DatabasePool) -> Arc<PmsPairCommandOwner> {
    Arc::new(
        PmsPairCommandOwner::try_new(BTreeMap::from([(
            CompanyId::new("company-1").unwrap(),
            PmsPairTenant::new(pool.clone(), actor(), "POS room charge".into()),
        )]))
        .unwrap(),
    )
}

fn cmd_input(command_id: &str, amount: i64) -> CommandInput {
    CommandInput {
        command_id: command_id.to_owned(),
        pair_id: pair_id(),
        package_id: "pos".to_owned(),
        kind: "charge_to_room".to_owned(),
        purpose: "charge".to_owned(),
        fields: vec![(cmd_key(), amount)],
        target: None,
    }
}

fn envelope(command_id: &str, company: &str, amount: i64) -> CommandEnvelope {
    let fields = vec![ProjectedField {
        key: cmd_key(),
        value: amount,
        masked: false,
    }];
    let target = targeted_input(command_id, amount, "stay-1").target;
    CommandEnvelope {
        command_id: command_id.to_owned(),
        pair_id: pair_id(),
        company_id: CompanyId::new(company).unwrap(),
        package_id: "pos".to_owned(),
        kind: "charge_to_room".to_owned(),
        purpose: "charge".to_owned(),
        payload_hash: command_payload_hash_targeted(
            &pair_id(),
            "pos",
            "charge_to_room",
            "charge",
            &fields,
            target.as_ref(),
        )
        .unwrap(),
        grant_revision: revision(),
        prepared_at: 900,
        fields,
        target,
    }
}

fn source_identity() -> PairInstallationIdentity {
    use sha2::Digest;
    PairInstallationIdentity {
        installation_id: "install-a".to_owned(),
        fingerprint: sha2::Sha256::digest(&[0xdd; 32])
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
        public_key: "d".repeat(64),
    }
}

fn local_identity() -> PairInstallationIdentity {
    PairInstallationIdentity {
        installation_id: "install-b".to_owned(),
        fingerprint: "b".repeat(64),
        public_key: "e".repeat(64),
    }
}

fn http_transport(port: u16, identity: PairInstallationIdentity) -> HttpPairCommandTransport {
    HttpPairCommandTransport::new(
        BTreeMap::from([("pair-1".to_owned(), format!("http://127.0.0.1:{port}"))]),
        Some(identity),
    )
    .with_source_registry(source_registry())
}

fn seal_key() -> erpx_catalog::SealKey {
    erpx_catalog::SealKey::from_seed(&[7u8; 32]).unwrap()
}

fn sealed_transport(port: u16) -> HttpPairCommandTransport {
    http_transport(port, source_identity()).with_seal(PairEnvelopeSealant { key: seal_key() })
}

fn targeted_input(command_id: &str, amount: i64, stay_id: &str) -> CommandInput {
    let mut input = cmd_input(command_id, amount);
    input.target = Some(CommandTarget {
        property_id: "property-1".to_owned(),
        account_id: "account-1".to_owned(),
        stay_id: stay_id.to_owned(),
    });
    input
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
    ) -> PairFuture<
        'a,
        Option<erpx_identity_access_server::public::field_sharing::CommandReceipt>,
        Self::Error,
    > {
        self.inner.lookup_receipt(command_id)
    }
}

struct DropAck {
    inner: HttpPairCommandTransport,
    ack: bool,
    lookup: bool,
}

impl PairCommandTransport for DropAck {
    type Error = FieldSharingError;

    fn send<'a>(
        &'a mut self,
        envelope: &'a CommandEnvelope,
    ) -> PairFuture<'a, TransportReply, Self::Error> {
        Box::pin(async move {
            let reply = self.inner.send(envelope).await;
            if self.ack {
                self.ack = false;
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
    ) -> PairFuture<
        'a,
        Option<erpx_identity_access_server::public::field_sharing::CommandReceipt>,
        Self::Error,
    > {
        Box::pin(async move {
            if self.lookup {
                self.lookup = false;
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "PAIR_TRANSPORT_UNAVAILABLE",
                    "The peer installation did not answer.",
                )
                .into());
            }
            self.inner.lookup_receipt(command_id).await
        })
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

async fn run_verify<T>(
    pool: &DatabasePool,
    transport: &mut T,
    command_id: &str,
    now: i64,
) -> Result<CommandTransportOutcome, FieldSharingError>
where
    T: PairCommandTransport<Error = FieldSharingError> + Send + 'static,
{
    let command_id = command_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run_with_context::<CommandTransportOutcome, BusinessError, T, _>(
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

async fn run_reconcile<T>(
    pool: &DatabasePool,
    transport: &mut T,
    command_id: &str,
    now: i64,
) -> Result<erpx_identity_access_server::public::field_sharing::QueuedReplayReport, FieldSharingError>
where
    T: PairCommandTransport<Error = FieldSharingError> + Send + 'static,
{
    let command_ids = vec![command_id.to_owned()];
    PgUnitOfWork::new(pool.clone())
        .run_with_context::<_, BusinessError, T, _>(
            TransactionOptions::default(),
            transport,
            move |connection, transport| {
                let command_ids = command_ids.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    reconcile_queued_pair_commands(
                        &mut repository,
                        transport,
                        "pair-1",
                        &command_ids,
                        QueuedReplayTrigger::NetworkRecovered,
                        now,
                    )
                    .await
                })
            },
        )
        .await
}

fn submit_authority() -> PosPairSubmitAuthority {
    PosPairSubmitAuthority {
        company_id: CompanyId::new("company-1").unwrap(),
        branch_id: RecordId::new("north").unwrap(),
        holding_id: HoldingId::new("holding-1").unwrap(),
        user_id: UserId::new("user-1").unwrap(),
        local_installation_id: InstallationId::new("install-a").unwrap(),
        offline_grant: Some(WorkflowOfflineGrant {
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: Some(RecordId::new("north").unwrap()),
            department_id: None,
            user_id: UserId::new("user-1").unwrap(),
            session_id: RecordId::new("session-1").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            assignment_version: 1,
            role: "cashier".to_owned(),
            role_revision: 1,
            identity_version: 1,
            selection_revision: 1,
            hr_appointment_version: None,
            emergency_until: None,
            expires_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64 + 3_600_000)
                .unwrap_or(0),
        }),
    }
}

fn submit_request(command_id: &str, amount: i64) -> PosRoomChargeSubmitRequest {
    PosRoomChargeSubmitRequest {
        command_id: command_id.to_owned(),
        pair_id: "pair-1".to_owned(),
        amount_minor: amount,
        property_id: "property-1".to_owned(),
        stay_id: "stay-1".to_owned(),
        account_id: "account-1".to_owned(),
        sale_operation_id: None,
        currency: String::new(),
    }
}

async fn run_submit(
    pool: &DatabasePool,
    transport: &mut HttpPairCommandTransport,
    request: PosRoomChargeSubmitRequest,
) -> Result<CommandTransportOutcome, BusinessError> {
    submit_pos_room_charge(pool, transport, &submit_authority(), &request).await
}

async fn count(pool: &DatabasePool, sql: &'static str, id: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(sql)
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn target_count(pool: &DatabasePool, command_id: &str, stay_id: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1 AND target->>'stay_id'=$2",
    )
    .bind(command_id)
    .bind(stay_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn due(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar::<_, String>(
        "SELECT data_json::jsonb->>'due' FROM pms_records WHERE id='account-1'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap()
    .parse()
    .unwrap()
}

#[tokio::test]
async fn pos_pair_cross_server_charge_to_room_two_installations() {
    fixture::with_database(6, |pos| async move {
        fixture::with_database(6, |pms| async move {
            migrate(&pos).await;
            migrate(&pms).await;
            seed_pair(&pos).await;
            seed_pair(&pms).await;
            seed_pms(&pms).await;
            seed_stays(&pms).await;
            let backend = PairCommandBackend::new(
                [("holding-1".to_owned(), pms.clone())],
                owner(&pms),
                Some(local_identity()),
                BTreeMap::new(),
            ).with_charge_verifier(seal_key().verifying_key());
            let destination: Arc<dyn PairCommandDestination> = Arc::new(backend);
            let addr = serve(pair_command_router(destination)).await;
            let port = addr.port();
            let mut transport = sealed_transport(port);

            let happy = run_prepare(
                &pos,
                &mut transport,
                targeted_input("pair-xserver-0001", 1500, "stay-1"),
                300,
            )
            .await
            .unwrap();
            assert_eq!(happy.status, CommandStatus::Confirmed, "{happy:?}");
            assert_eq!(
                happy.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(happy.receipt.as_ref().unwrap().kind, "charge_to_room");
            assert_eq!(
                count(
                    &pos,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "pair-xserver-0001"
                )
                .await,
                1
            );
            assert_eq!(
                count(
                    &pms,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "pair-xserver-0001"
                )
                .await,
                1
            );
            assert_eq!(
                count(
                    &pms,
                    "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1",
                    "pair-xserver-0001"
                )
                .await,
                1
            );
            assert_eq!(due(&pms).await, 1500);

            let replay = run_prepare(
                &pos,
                &mut transport,
                targeted_input("pair-xserver-0001", 1500, "stay-1"),
                400,
            )
            .await
            .unwrap();
            assert_eq!(replay.status, CommandStatus::Confirmed, "{replay:?}");
            assert_eq!(
                count(
                    &pms,
                    "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1",
                    "pair-xserver-0001"
                )
                .await,
                1
            );
            assert_eq!(due(&pms).await, 1500);

            let mut dropping = DropReply {
                inner: sealed_transport(port),
                armed: true,
            };
            let lost = run_prepare(
                &pos,
                &mut dropping,
                targeted_input("pair-xserver-0002", 2500, "stay-1"),
                500,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome, "{lost:?}");
            assert!(lost.receipt.is_none());
            assert_eq!(
                count(
                    &pos,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "pair-xserver-0002"
                )
                .await,
                0
            );
            assert_eq!(
                count(
                    &pms,
                    "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1",
                    "pair-xserver-0002"
                )
                .await,
                1
            );
            assert_eq!(due(&pms).await, 4000);

            let verified = run_verify(&pos, &mut dropping, "pair-xserver-0002", 600)
                .await
                .unwrap();
            assert_eq!(verified.status, CommandStatus::Confirmed, "{verified:?}");
            assert_eq!(
                count(
                    &pos,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "pair-xserver-0002"
                )
                .await,
                1
            );
            assert_eq!(
                count(
                    &pms,
                    "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1",
                    "pair-xserver-0002"
                )
                .await,
                1
            );
            assert_eq!(due(&pms).await, 4000);

            let mut dropping2 = DropReply {
                inner: sealed_transport(port),
                armed: true,
            };
            let lost2 = run_prepare(
                &pos,
                &mut dropping2,
                targeted_input("pair-xserver-0003", 500, "stay-1"),
                700,
            )
            .await
            .unwrap();
            assert_eq!(lost2.status, CommandStatus::AwaitingOutcome, "{lost2:?}");
            assert_eq!(due(&pms).await, 4500);

            let mut fresh = sealed_transport(port);
            seed_binding(&pos, "pair-xserver-0003").await;
            let report = run_reconcile(&pos, &mut fresh, "pair-xserver-0003", 800)
                .await
                .unwrap();
            assert_eq!(report.outcomes.len(), 1, "{report:?}");
            assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
            assert!(report.outcomes[0].resent, "{report:?}");
            assert_eq!(report.outcomes[0].held, None, "{report:?}");
            assert_eq!(
                count(
                    &pos,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "pair-xserver-0003"
                )
                .await,
                1
            );
            assert_eq!(
                count(
                    &pms,
                    "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1",
                    "pair-xserver-0003"
                )
                .await,
                1
            );
            assert_eq!(due(&pms).await, 4500);

            let foreign = envelope("pair-xserver-0004", "company-2", 1500);
            let error = transport.send(&foreign).await.unwrap_err();
            assert_eq!(
                business_code(&error),
                "CROSS_COMPANY_PAIRING_FORBIDDEN"
            );
            assert_eq!(
                count(
                    &pms,
                    "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1",
                    "pair-xserver-0004"
                )
                .await,
                0
            );
            assert_eq!(
                count(
                    &pos,
                    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1",
                    "pair-xserver-0004"
                )
                .await,
                0
            );
            assert_eq!(due(&pms).await, 4500);

            let forged_identity = PairInstallationIdentity {
                installation_id: "install-b".to_owned(),
                fingerprint: "b".repeat(64),
                public_key: "e".repeat(64),
            };
            let mut forged = http_transport(port, forged_identity).with_seal(PairEnvelopeSealant { key: seal_key() });
            let forged_envelope = envelope("pair-xserver-0005", "company-1", 1500);
            assert!(forged.send(&forged_envelope).await.is_err());
            assert_eq!(
                count(
                    &pms,
                    "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1",
                    "pair-xserver-0005"
                )
                .await,
                0
            );
            assert_eq!(
                count(
                    &pms,
                    "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1",
                    "pair-xserver-0005"
                )
                .await,
                0
            );
            assert_eq!(due(&pms).await, 4500);
        })
        .await
    })
    .await;
}

type Seen = Arc<std::sync::Mutex<Vec<String>>>;

#[derive(Default)]
struct DropNext {
    post: bool,
    get: bool,
}

type Drops = Arc<std::sync::Mutex<DropNext>>;

fn arm_drops(drops: &Drops, post: bool, get: bool) {
    let mut flags = drops.lock().unwrap();
    flags.post = post;
    flags.get = get;
}

fn dropped_reply() -> axum::response::Response {
    axum::response::Response::builder()
        .status(axum::http::StatusCode::BAD_GATEWAY)
        .body(axum::body::Body::empty())
        .unwrap()
}

async fn drop_reply(
    axum::extract::State(drops): axum::extract::State<Drops>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let (post, get) = {
        let mut flags = drops.lock().unwrap();
        let post = flags.post && request.method() == axum::http::Method::POST;
        if post {
            flags.post = false;
        }
        let get = flags.get && request.method() == axum::http::Method::GET;
        if get {
            flags.get = false;
        }
        (post, get)
    };
    if get {
        return dropped_reply();
    }
    let response = next.run(request).await;
    if post {
        dropped_reply()
    } else {
        response
    }
}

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
    .with_charge_sealant(PairEnvelopeSealant { key: seal_key() })
    .with_source_registry(source_registry())
}

fn sender_backend_crossed(pool: &DatabasePool, port: u16, peer2_port: u16) -> PairCommandBackend {
    PairCommandBackend::new(
        [("holding-1".to_owned(), pool.clone())],
        Arc::new(DeniedPairCommandOwner),
        Some(source_identity()),
        BTreeMap::from([
            (
                "pair-1".to_owned(),
                PairPeerDestination::new(format!("http://127.0.0.1:{port}")),
            ),
            (
                "pair-2".to_owned(),
                PairPeerDestination::new(format!("http://127.0.0.1:{peer2_port}")),
            ),
        ]),
    )
    .with_charge_sealant(PairEnvelopeSealant { key: seal_key() })
    .with_source_registry(source_registry())
}

fn propose2() -> ProposePair {
    ProposePair {
        id: RecordId::new("pair-2").unwrap(),
        holding_id: HoldingId::new("holding-1").unwrap(),
        company_id: CompanyId::new("company-1").unwrap(),
        initiator_company_id: CompanyId::new("company-1").unwrap(),
        peer_company_id: CompanyId::new("company-1").unwrap(),
        initiator_installation_id: InstallationId::new("install-a").unwrap(),
        peer_installation_id: InstallationId::new("install-c").unwrap(),
        peer_fingerprint: "c".repeat(64),
        confirmed_fingerprint: "c".repeat(64),
        agreement_ref: "agreement-2".to_owned(),
        grant_revision: revision(),
        initiator_person_id: "person-initiator".to_owned(),
        initiator_user_id: UserId::new("user-initiator").unwrap(),
        proposed_at: 100,
        effective_at: None,
        expires_at: None,
    }
}

fn decide2() -> DecidePair {
    DecidePair {
        approver_person_id: "person-peer".to_owned(),
        approver_user_id: UserId::new("user-peer").unwrap(),
        peer_fingerprint: "c".repeat(64),
        peer_grant_revision: revision(),
        expected_version: 1,
    }
}

async fn seed_pair2(pool: &DatabasePool) {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = propose2();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                propose_installation_pair(&mut repository, input).await
            })
        })
        .await
        .unwrap();
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = decide2();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                decide_installation_pair(&mut repository, "pair-2", &input, 200).await
            })
        })
        .await
        .unwrap();
}

struct FailBeforeSend;

impl PairCommandTransport for FailBeforeSend {
    type Error = FieldSharingError;

    fn send<'a>(
        &'a mut self,
        _envelope: &'a CommandEnvelope,
    ) -> PairFuture<'a, TransportReply, Self::Error> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PAIR_TRANSPORT_UNAVAILABLE",
                "The peer installation did not answer.",
            )
            .into())
        })
    }

    fn lookup_receipt<'a>(
        &'a mut self,
        _command_id: &'a str,
    ) -> PairFuture<
        'a,
        Option<erpx_identity_access_server::public::field_sharing::CommandReceipt>,
        Self::Error,
    > {
        Box::pin(async move { Ok(None) })
    }
}

#[tokio::test]
async fn pos_pair_backend_verify_restart_no_resend() {
    fixture::with_database(6, |pos| async move {
        fixture::with_database(6, |pms| async move {
            migrate(&pos).await;
            migrate(&pms).await;
            seed_pair(&pos).await;
            seed_pair(&pms).await;
            seed_pair2(&pos).await;
            seed_pms(&pms).await;
            seed_stays(&pms).await;
            let seen: Seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let backend = PairCommandBackend::new(
                [("holding-1".to_owned(), pms.clone())],
                owner(&pms),
                Some(local_identity()),
                BTreeMap::new(),
            ).with_charge_verifier(seal_key().verifying_key());
            let destination: Arc<dyn PairCommandDestination> = Arc::new(backend);
            let app = pair_command_router(destination)
                .layer(axum::middleware::from_fn_with_state(seen.clone(), record));
            let addr = serve(app).await;
            let port = addr.port();
            let receipts =
                "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1";
            let entries = "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1";

            let mut dropping = DropReply {
                inner: sealed_transport(port),
                armed: true,
            };
            let lost = run_prepare(
                &pos,
                &mut dropping,
                targeted_input("pair-restart-0001", 1500, "stay-1"),
                300,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome, "{lost:?}");
            assert!(lost.receipt.is_none());
            assert_eq!(count(&pos, receipts, "pair-restart-0001").await, 0);
            assert_eq!(count(&pms, entries, "pair-restart-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_eq!(
                seen_log(&seen),
                vec!["POST /internal/installation-pairs/pair-1/commands".to_owned()]
            );

            let restarted = sender_backend(&pos, port, true);
            let verified = restarted
                .verify_pair_command("pair-1", "pair-restart-0001", 400)
                .await
                .unwrap();
            assert_eq!(verified.status, CommandStatus::Confirmed, "{verified:?}");
            assert_eq!(
                verified.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(
                verified.receipt.as_ref().unwrap().command_id,
                "pair-restart-0001"
            );
            assert_eq!(count(&pos, receipts, "pair-restart-0001").await, 1);
            assert_eq!(count(&pms, receipts, "pair-restart-0001").await, 1);
            assert_eq!(count(&pms, entries, "pair-restart-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_eq!(
                seen_log(&seen),
                vec![
                    "POST /internal/installation-pairs/pair-1/commands".to_owned(),
                    "GET /internal/installation-pairs/pair-1/commands/pair-restart-0001"
                        .to_owned(),
                ]
            );

            let restarted = sender_backend(&pos, port, true);
            let again = restarted
                .verify_pair_command("pair-1", "pair-restart-0001", 500)
                .await
                .unwrap();
            assert_eq!(again.status, CommandStatus::Confirmed, "{again:?}");
            assert_eq!(seen_log(&seen).len(), 2);
            assert_eq!(count(&pos, receipts, "pair-restart-0001").await, 1);

            let restarted = sender_backend(&pos, port, true);
            let unknown = restarted
                .verify_pair_command("pair-1", "pair-restart-unknown", 600)
                .await;
            assert_eq!(unknown.unwrap_err().code, "PAIR_COMMAND_NOT_FOUND");
            assert_eq!(seen_log(&seen).len(), 2);
            assert_eq!(count(&pos, receipts, "pair-restart-unknown").await, 0);

            let dead_port = {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                listener.local_addr().unwrap().port()
            };
            let restarted = sender_backend_crossed(&pos, port, dead_port);
            let crossed = restarted
                .verify_pair_command("pair-2", "pair-restart-0001", 700)
                .await;
            assert_eq!(
                crossed.unwrap_err().code,
                "INSTALLATION_PAIR_NOT_FOUND"
            );
            assert_eq!(seen_log(&seen).len(), 2);
            assert!(
                seen_log(&seen)
                    .iter()
                    .all(|line| !line.contains("pair-2"))
            );
            assert_eq!(count(&pos, receipts, "pair-restart-0001").await, 1);
            assert_eq!(count(&pms, entries, "pair-restart-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);

            let bare = sender_backend(&pos, port, true);
            let short = bare
                .verify_pair_command("pair-1", "pair-restart-0001", 800)
                .await
                .unwrap();
            assert_eq!(short.status, CommandStatus::Confirmed, "{short:?}");
            assert_eq!(seen_log(&seen).len(), 2);
            assert_eq!(count(&pos, receipts, "pair-restart-0001").await, 1);

            let mut dropping2 = DropReply {
                inner: sealed_transport(port),
                armed: true,
            };
            let lost2 = run_prepare(
                &pos,
                &mut dropping2,
                targeted_input("pair-restart-0002", 500, "stay-1"),
                900,
            )
            .await
            .unwrap();
            assert_eq!(lost2.status, CommandStatus::AwaitingOutcome, "{lost2:?}");
            assert_eq!(count(&pms, entries, "pair-restart-0002").await, 1);
            assert_eq!(due(&pms).await, 2000);
            assert_eq!(seen_log(&seen).len(), 3);

            let dead_port = {
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
                listener.local_addr().unwrap().port()
            };
            let bare = sender_backend(&pos, dead_port, true);
            let awaiting = bare
                .verify_pair_command("pair-1", "pair-restart-0002", 1000)
                .await
                .unwrap();
            assert_eq!(
                awaiting.status,
                CommandStatus::AwaitingOutcome,
                "{awaiting:?}"
            );
            assert!(awaiting.receipt.is_none());
            assert_eq!(count(&pos, receipts, "pair-restart-0002").await, 0);
            assert_eq!(due(&pms).await, 2000);
            assert_eq!(
                seen_log(&seen),
                vec![
                    "POST /internal/installation-pairs/pair-1/commands".to_owned(),
                    "GET /internal/installation-pairs/pair-1/commands/pair-restart-0001"
                        .to_owned(),
                    "POST /internal/installation-pairs/pair-1/commands".to_owned(),
                ]
            );

            seed_binding(&pos, "pair-restart-0002").await;
            let restarted = sender_backend(&pos, port, true);
            let replayed = restarted
                .replay_pair_commands("pair-1", QueuedReplayTrigger::NetworkRecovered, 1100)
                .await
                .unwrap();
            assert_eq!(replayed.outcomes.len(), 1, "{replayed:?}");
            assert_eq!(replayed.outcomes[0].command_id, "pair-restart-0002");
            assert_eq!(
                replayed.outcomes[0].status,
                CommandStatus::Confirmed,
                "{replayed:?}"
            );
            assert!(!replayed.outcomes[0].resent, "{replayed:?}");
            assert_eq!(replayed.outcomes[0].held, None, "{replayed:?}");
            assert_eq!(count(&pos, receipts, "pair-restart-0002").await, 1);
            assert_eq!(count(&pms, entries, "pair-restart-0002").await, 1);
            assert_eq!(due(&pms).await, 2000);
            assert_eq!(seen_log(&seen).len(), 4);
            assert_eq!(
                seen_log(&seen)[3],
                "GET /internal/installation-pairs/pair-1/commands/pair-restart-0002"
            );

            let mut plain = sealed_transport(port);
            let mismatch = run_prepare(
                &pos,
                &mut plain,
                targeted_input("pair-restart-0001", 1400, "stay-1"),
                1200,
            )
            .await
            .unwrap();
            assert_eq!(mismatch.status, CommandStatus::Conflicted, "{mismatch:?}");
            assert_eq!(seen_log(&seen).len(), 4);
            assert_eq!(count(&pos, receipts, "pair-restart-0001").await, 1);
            assert_eq!(count(&pms, entries, "pair-restart-0001").await, 1);
            assert_eq!(due(&pms).await, 2000);

            let mut fail_before = FailBeforeSend;
            let unsent = run_prepare(
                &pos,
                &mut fail_before,
                targeted_input("pair-restart-0003", 700, "stay-1"),
                1300,
            )
            .await
            .unwrap();
            assert_eq!(unsent.status, CommandStatus::AwaitingOutcome, "{unsent:?}");
            assert!(unsent.receipt.is_none());
            assert_eq!(count(&pos, receipts, "pair-restart-0003").await, 0);
            assert_eq!(count(&pms, entries, "pair-restart-0003").await, 0);
            assert_eq!(seen_log(&seen).len(), 4);
            assert_eq!(due(&pms).await, 2000);

            let mut fresh = sealed_transport(port);
            seed_binding(&pos, "pair-restart-0003").await;
            let delivered = run_reconcile(&pos, &mut fresh, "pair-restart-0003", 1400)
                .await
                .unwrap();
            assert_eq!(delivered.outcomes.len(), 1, "{delivered:?}");
            assert_eq!(delivered.outcomes[0].status, CommandStatus::Confirmed);
            assert!(delivered.outcomes[0].resent, "{delivered:?}");
            assert_eq!(delivered.outcomes[0].held, None, "{delivered:?}");
            assert_eq!(count(&pos, receipts, "pair-restart-0003").await, 1);
            assert_eq!(count(&pms, entries, "pair-restart-0003").await, 1);
            assert_eq!(due(&pms).await, 2700);
            assert_eq!(seen_log(&seen).len(), 5);
            assert_eq!(
                seen_log(&seen)[4],
                "POST /internal/installation-pairs/pair-1/commands"
            );
        })
        .await
    })
    .await;
}

#[tokio::test]
async fn pos_pair_targeted_room_replay_restart_sealed_postgres() {
    fixture::with_database(6, |pos| async move {
        fixture::with_database(6, |pms| async move {
            migrate(&pos).await;
            migrate(&pms).await;
            seed_pair(&pos).await;
            seed_pair(&pms).await;
            seed_pms(&pms).await;
            seed_stays(&pms).await;
            let seen: Seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let backend = PairCommandBackend::new(
                [("holding-1".to_owned(), pms.clone())],
                owner(&pms),
                Some(local_identity()),
                BTreeMap::new(),
            )
            .with_charge_verifier(seal_key().verifying_key());
            let destination: Arc<dyn PairCommandDestination> = Arc::new(backend);
            let app = pair_command_router(destination)
                .layer(axum::middleware::from_fn_with_state(seen.clone(), record));
            let addr = serve(app).await;
            let port = addr.port();
            let receipts =
                "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1";
            let entries = "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1";
            let post = "POST /internal/installation-pairs/pair-1/commands".to_owned();

            let mut sealed = sealed_transport(port);
            let happy = run_prepare(
                &pos,
                &mut sealed,
                targeted_input("pair-room-0001", 1500, "stay-1"),
                300,
            )
            .await
            .unwrap();
            assert_eq!(happy.status, CommandStatus::Confirmed, "{happy:?}");
            assert_eq!(
                happy.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(count(&pos, receipts, "pair-room-0001").await, 1);
            assert_eq!(count(&pms, receipts, "pair-room-0001").await, 1);
            assert_eq!(count(&pms, entries, "pair-room-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_eq!(target_count(&pos, "pair-room-0001", "stay-1").await, 1);
            assert_eq!(target_count(&pms, "pair-room-0001", "stay-1").await, 1);
            assert_eq!(seen_log(&seen), vec![post.clone()]);

            let mut fresh = sealed_transport(port);
            let repeat = run_prepare(
                &pos,
                &mut fresh,
                targeted_input("pair-room-0001", 1500, "stay-1"),
                400,
            )
            .await
            .unwrap();
            assert_eq!(repeat.status, CommandStatus::Confirmed, "{repeat:?}");
            assert_eq!(seen_log(&seen), vec![post.clone()]);
            assert_eq!(count(&pms, entries, "pair-room-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);

            let mut fresh = sealed_transport(port);
            let changed = run_prepare(
                &pos,
                &mut fresh,
                targeted_input("pair-room-0001", 1500, "stay-2"),
                500,
            )
            .await
            .unwrap();
            assert_eq!(changed.status, CommandStatus::Conflicted, "{changed:?}");
            assert_eq!(
                changed.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(seen_log(&seen), vec![post.clone()]);
            assert_eq!(count(&pos, receipts, "pair-room-0001").await, 1);
            assert_eq!(count(&pms, receipts, "pair-room-0001").await, 1);
            assert_eq!(count(&pms, entries, "pair-room-0001").await, 1);
            assert_eq!(target_count(&pos, "pair-room-0001", "stay-1").await, 1);
            assert_eq!(target_count(&pms, "pair-room-0001", "stay-1").await, 1);
            assert_eq!(due(&pms).await, 1500);

            let mut dropping = DropReply {
                inner: sealed_transport(port),
                armed: true,
            };
            let lost = run_prepare(
                &pos,
                &mut dropping,
                targeted_input("pair-room-0002", 2500, "stay-1"),
                600,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome, "{lost:?}");
            assert!(lost.receipt.is_none());
            assert_eq!(count(&pos, receipts, "pair-room-0002").await, 0);
            assert_eq!(count(&pms, entries, "pair-room-0002").await, 1);
            assert_eq!(due(&pms).await, 4000);
            assert_eq!(seen_log(&seen), vec![post.clone(), post.clone()]);

            let restarted = sender_backend(&pos, port, true);
            let verified = restarted
                .verify_pair_command("pair-1", "pair-room-0002", 700)
                .await
                .unwrap();
            assert_eq!(verified.status, CommandStatus::Confirmed, "{verified:?}");
            assert_eq!(
                verified.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(count(&pos, receipts, "pair-room-0002").await, 1);
            assert_eq!(count(&pms, receipts, "pair-room-0002").await, 1);
            assert_eq!(count(&pms, entries, "pair-room-0002").await, 1);
            assert_eq!(due(&pms).await, 4000);
            assert_eq!(
                seen_log(&seen),
                vec![
                    post.clone(),
                    post.clone(),
                    "GET /internal/installation-pairs/pair-1/commands/pair-room-0002".to_owned(),
                ]
            );

            let mut dropping = DropReply {
                inner: sealed_transport(port),
                armed: true,
            };
            let lost = run_prepare(
                &pos,
                &mut dropping,
                targeted_input("pair-room-0003", 500, "stay-1"),
                800,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome, "{lost:?}");
            assert_eq!(count(&pos, receipts, "pair-room-0003").await, 0);
            assert_eq!(count(&pms, entries, "pair-room-0003").await, 1);
            assert_eq!(due(&pms).await, 4500);
            assert_eq!(seen_log(&seen).len(), 4);

            let mut fresh = sealed_transport(port);
            seed_binding(&pos, "pair-room-0003").await;
            let report = run_reconcile(&pos, &mut fresh, "pair-room-0003", 900)
                .await
                .unwrap();
            assert_eq!(report.outcomes.len(), 1, "{report:?}");
            assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
            assert!(report.outcomes[0].resent, "{report:?}");
            assert_eq!(report.outcomes[0].held, None, "{report:?}");
            assert_eq!(count(&pos, receipts, "pair-room-0003").await, 1);
            assert_eq!(count(&pms, receipts, "pair-room-0003").await, 1);
            assert_eq!(count(&pms, entries, "pair-room-0003").await, 1);
            assert_eq!(target_count(&pos, "pair-room-0003", "stay-1").await, 1);
            assert_eq!(due(&pms).await, 4500);
            assert_eq!(seen_log(&seen).len(), 5);
            assert_eq!(seen_log(&seen)[4], post.clone());

            let mut dropping = DropReply {
                inner: sealed_transport(port),
                armed: true,
            };
            let lost = run_prepare(
                &pos,
                &mut dropping,
                targeted_input("pair-room-0004", 700, "stay-1"),
                1000,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome, "{lost:?}");
            assert_eq!(count(&pms, entries, "pair-room-0004").await, 1);
            assert_eq!(due(&pms).await, 5200);
            assert_eq!(seen_log(&seen).len(), 6);

            let mut fresh = sealed_transport(port);
            let changed = run_prepare(
                &pos,
                &mut fresh,
                targeted_input("pair-room-0004", 700, "stay-2"),
                1100,
            )
            .await
            .unwrap();
            assert_eq!(changed.status, CommandStatus::Conflicted, "{changed:?}");
            assert!(changed.receipt.is_none());
            assert_eq!(count(&pos, receipts, "pair-room-0004").await, 0);
            assert_eq!(count(&pms, entries, "pair-room-0004").await, 1);
            assert_eq!(target_count(&pos, "pair-room-0004", "stay-1").await, 1);
            assert_eq!(due(&pms).await, 5200);
            assert_eq!(seen_log(&seen).len(), 6);

            let mut fresh = sealed_transport(port);
            seed_binding(&pos, "pair-room-0004").await;
            let report = run_reconcile(&pos, &mut fresh, "pair-room-0004", 1200)
                .await
                .unwrap();
            assert_eq!(report.outcomes.len(), 1, "{report:?}");
            assert_eq!(report.outcomes[0].status, CommandStatus::Confirmed);
            assert!(report.outcomes[0].resent, "{report:?}");
            assert_eq!(report.outcomes[0].held, None, "{report:?}");
            assert_eq!(count(&pos, receipts, "pair-room-0004").await, 1);
            assert_eq!(count(&pms, entries, "pair-room-0004").await, 1);
            assert_eq!(due(&pms).await, 5200);
            assert_eq!(seen_log(&seen).len(), 7);
        })
        .await
    })
    .await;
}

async fn pg_now(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar::<_, i64>("SELECT floor(extract(epoch from clock_timestamp())*1000)::bigint")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn seed_binding(pool: &DatabasePool, command_id: &str) {
    let binding = CommandCallerBinding {
        command_id: command_id.to_owned(),
        pair_id: pair_id(),
        company_id: CompanyId::new("company-1").unwrap(),
        holding_id: HoldingId::new("holding-1").unwrap(),
        branch_id: RecordId::new("north").unwrap(),
        user_id: UserId::new("user-1").unwrap(),
        submitted_at: 350,
    };
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let binding = binding.clone();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                repository.save_command_caller_binding(&binding).await
            })
        })
        .await
        .unwrap();
}

async fn insert_field_tombstone(pool: &DatabasePool) {
    sqlx::query(
        "INSERT INTO installation_pair_field_revocations(pair_id,scope,app_id,module_id,\
         record_type,field_id,grant_revision,field_version,revoked_at,approver_person_id,\
         reason,retention,evidence_under_hold,created_at,updated_at) VALUES \
         ('pair-1','field','pos','pos','room_charge','room_charge.amount',$1,1,450,\
         'person-peer','field-revoked-test','retain',true,450,450) \
         ON CONFLICT(pair_id,scope,app_id,module_id,record_type,field_id,field_version) DO NOTHING",
    )
    .bind(revision())
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn tombstone_count(pool: &DatabasePool) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM installation_pair_field_revocations WHERE pair_id='pair-1'",
    )
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn pair_state(pool: &DatabasePool) -> String {
    sqlx::query_scalar::<_, String>("SELECT state FROM installation_pairs WHERE id='pair-1'")
        .fetch_one(pool.raw())
        .await
        .unwrap()
}

async fn run_revoke(pool: &DatabasePool, now: i64) {
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                revoke_installation_pair(&mut repository, "pair-1", 2, now).await
            })
        })
        .await
        .unwrap();
}

async fn run_restore(
    restored: &DatabasePool,
    authoritative: &DatabasePool,
    apply: bool,
) -> Result<RestoreBarrierReceipt, FieldSharingError> {
    let request = RestoreBarrierRequest {
        pair_id: pair_id(),
        holding_id: HoldingId::new("holding-1").unwrap(),
        company_id: CompanyId::new("company-1").unwrap(),
        backup_at: 400,
    };
    let now = 4_000_000_000_000_000i64;
    let mut restored_connection = restored.raw().acquire().await.unwrap();
    let mut source_connection = authoritative.raw().acquire().await.unwrap();
    let begin = if apply {
        "BEGIN ISOLATION LEVEL SERIALIZABLE"
    } else {
        "BEGIN ISOLATION LEVEL SERIALIZABLE READ ONLY"
    };
    let mut transaction = (&mut *restored_connection).begin_with(begin).await.unwrap();
    let source = FieldSharingAuthoritativeSource::new(
        &mut *source_connection,
        pair_id(),
        HoldingId::new("holding-1").unwrap(),
        CompanyId::new("company-1").unwrap(),
        InstallationId::new("install-a").unwrap(),
    );
    let mut repository = PgFieldSharing::with_authoritative_source(&mut transaction, source);
    let result = if apply {
        reapply_pending_revocations_after_restore(&mut repository, &request, now).await
    } else {
        require_restored_state_current(&mut repository, &request, now).await
    };
    drop(repository);
    match result {
        Ok(receipt) => {
            if apply {
                transaction.commit().await.unwrap();
            } else {
                transaction.rollback().await.unwrap();
            }
            Ok(receipt)
        }
        Err(error) => {
            transaction.rollback().await.unwrap();
            Err(error)
        }
    }
}

fn business_code(error: &FieldSharingError) -> &'static str {
    match error {
        erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(e) => e.code,
        erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(e) => {
            panic!("persistence: {e}")
        }
    }
}

#[tokio::test]
async fn pos_pair_revocation_blocks_stale_queue_and_peer_delivery_postgres() {
    fixture::with_database(6, |pos| async move {
        fixture::with_database(6, |pms| async move {
            migrate(&pos).await;
            migrate(&pms).await;
            seed_pair(&pos).await;
            seed_pair(&pms).await;
            seed_pms(&pms).await;
            seed_stays(&pms).await;
            let seen: Seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let backend = PairCommandBackend::new(
                [("holding-1".to_owned(), pms.clone())],
                owner(&pms),
                Some(local_identity()),
                BTreeMap::new(),
            )
            .with_charge_verifier(seal_key().verifying_key());
            let destination: Arc<dyn PairCommandDestination> = Arc::new(backend);
            let app = pair_command_router(destination)
                .layer(axum::middleware::from_fn_with_state(seen.clone(), record));
            let addr = serve(app).await;
            let port = addr.port();
            let receipts =
                "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1";
            let entries =
                "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1";
            let post = "POST /internal/installation-pairs/pair-1/commands".to_owned();
            assert_eq!(pair_state(&pos).await, "active");
            assert_eq!(tombstone_count(&pos).await, 0);
            let mut sealed = sealed_transport(port);
            let happy = run_prepare(
                &pos,
                &mut sealed,
                targeted_input("rev-0001", 1500, "stay-1"),
                300,
            )
            .await
            .unwrap();
            assert_eq!(happy.status, CommandStatus::Confirmed, "{happy:?}");
            assert_eq!(count(&pos, receipts, "rev-0001").await, 1);
            assert_eq!(count(&pms, receipts, "rev-0001").await, 1);
            assert_eq!(count(&pms, entries, "rev-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_eq!(seen_log(&seen), vec![post.clone()]);
            let mut fail_before = FailBeforeSend;
            for (command_id, amount) in [("rev-0002", 2500), ("rev-0003", 700)] {
                let queued = run_prepare(
                    &pos,
                    &mut fail_before,
                    targeted_input(command_id, amount, "stay-1"),
                    400,
                )
                .await
                .unwrap();
                assert_eq!(queued.status, CommandStatus::AwaitingOutcome, "{queued:?}");
                assert!(queued.receipt.is_none());
                assert_eq!(count(&pos, receipts, command_id).await, 0);
                assert_eq!(count(&pms, entries, command_id).await, 0);
                seed_binding(&pos, command_id).await;
            }
            assert_eq!(due(&pms).await, 1500);
            assert_eq!(seen_log(&seen), vec![post.clone()]);
            insert_field_tombstone(&pos).await;
            assert_eq!(tombstone_count(&pos).await, 1);
            let mut fresh = sealed_transport(port);
            let held2 = run_reconcile(&pos, &mut fresh, "rev-0002", 500).await.unwrap();
            assert_eq!(held2.outcomes.len(), 1, "{held2:?}");
            assert_eq!(
                held2.outcomes[0].held.as_deref(),
                Some("FIELD_SHARING_REVOKED"),
                "{held2:?}"
            );
            assert!(!held2.outcomes[0].resent, "{held2:?}");
            assert_eq!(
                held2.outcomes[0].status,
                CommandStatus::AwaitingOutcome,
                "{held2:?}"
            );
            assert_eq!(count(&pos, receipts, "rev-0002").await, 0);
            assert_eq!(count(&pms, entries, "rev-0002").await, 0);
            assert_eq!(due(&pms).await, 1500);
            assert_eq!(seen_log(&seen).iter().filter(|line| **line == post).count(), 1);
            let blocked = run_prepare(
                &pos,
                &mut fresh,
                targeted_input("rev-0004", 900, "stay-1"),
                550,
            )
            .await
            .unwrap_err();
            assert_eq!(business_code(&blocked), "FIELD_SHARING_REVOKED");
            assert_eq!(count(&pos, receipts, "rev-0004").await, 0);
            assert_eq!(count(&pms, entries, "rev-0004").await, 0);
            insert_field_tombstone(&pms).await;
            assert_eq!(tombstone_count(&pms).await, 1);
            let mut sealed2 = sealed_transport(port);
            let stale = envelope("rev-0002", "company-1", 2500);
            let reply = sealed2.send(&stale).await.unwrap();
            let TransportReply::Receipt(denied) = reply else {
                panic!("stale envelope must return a receipt reply");
            };
            assert_eq!(denied.outcome, ReceiptOutcome::Denied, "{denied:?}");
            assert_eq!(
                denied.reason.as_deref(),
                Some("FIELD_SHARING_REVOKED"),
                "{denied:?}"
            );
            assert_eq!(count(&pms, receipts, "rev-0002").await, 1);
            assert_eq!(count(&pms, entries, "rev-0002").await, 0);
            assert_eq!(due(&pms).await, 1500);
            let verified = sender_backend(&pos, port, true)
                .verify_pair_command("pair-1", "rev-0002", 600)
                .await
                .unwrap();
            assert_eq!(verified.status, CommandStatus::Denied, "{verified:?}");
            assert_eq!(
                verified.held.as_deref(),
                Some("FIELD_SHARING_REVOKED"),
                "{verified:?}"
            );
            assert_eq!(count(&pos, receipts, "rev-0002").await, 1);
            assert_eq!(count(&pms, entries, "rev-0002").await, 0);
            assert_eq!(due(&pms).await, 1500);
            let revoke_now = pg_now(&pos).await;
            run_revoke(&pos, revoke_now).await;
            assert_eq!(pair_state(&pos).await, "revoked");
            assert_eq!(tombstone_count(&pos).await, 2);
            let mut fresh3 = sealed_transport(port);
            let held3 = run_reconcile(&pos, &mut fresh3, "rev-0003", revoke_now + 1000)
                .await
                .unwrap();
            assert_eq!(held3.outcomes.len(), 1, "{held3:?}");
            assert_eq!(
                held3.outcomes[0].held.as_deref(),
                Some("INSTALLATION_PAIR_REVOKED"),
                "{held3:?}"
            );
            assert!(!held3.outcomes[0].resent, "{held3:?}");
            assert_eq!(count(&pos, receipts, "rev-0003").await, 0);
            assert_eq!(count(&pms, entries, "rev-0003").await, 0);
            assert_eq!(due(&pms).await, 1500);
            assert_eq!(seen_log(&seen).iter().filter(|line| **line == post).count(), 2);
            assert_eq!(pair_state(&pms).await, "active");
            let pending_error = run_restore(&pms, &pos, false).await.unwrap_err();
            assert_eq!(business_code(&pending_error), "RESTORE_BARRIER_PENDING");
            assert_eq!(pair_state(&pms).await, "active");
            assert_eq!(tombstone_count(&pms).await, 1);
            let applied = run_restore(&pms, &pos, true).await.unwrap();
            assert_eq!(applied.pending_count, 2, "{applied:?}");
            assert_eq!(applied.applied_count, 1, "{applied:?}");
            assert_eq!(applied.already_present_count, 1, "{applied:?}");
            assert!(applied.pair_reconciled, "{applied:?}");
            assert_eq!(pair_state(&pms).await, "revoked");
            assert_eq!(tombstone_count(&pms).await, 2);
            assert_eq!(count(&pms, entries, "rev-0002").await, 0);
            assert_eq!(due(&pms).await, 1500);
            let again = run_restore(&pms, &pos, true).await.unwrap();
            assert_eq!(again.applied_count, 0, "{again:?}");
            assert_eq!(again.already_present_count, 2, "{again:?}");
            assert!(!again.pair_reconciled, "{again:?}");
            assert_eq!(tombstone_count(&pms).await, 2);
            assert_eq!(pair_state(&pms).await, "revoked");
        })
        .await
    })
    .await;
}

async fn assert_a0001pms_entry(pool: &DatabasePool, command_id: &str, amount: i64) {
    let data_json = sqlx::query_scalar::<_, String>(
        "SELECT data_json FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1",
    )
    .bind(command_id)
    .fetch_one(pool.raw())
    .await
    .unwrap();
    let entry: serde_json::Value = serde_json::from_str(&data_json).unwrap();
    assert_eq!(entry["sourceKey"], json!(command_id));
    assert_eq!(entry["guestAccountId"], json!("account-1"));
    assert_eq!(entry["stayId"], json!("stay-1"));
    assert_eq!(entry["total"], json!(amount));
    assert_eq!(entry["net"], json!(amount));
}

async fn stored_receipt_outcome(pool: &DatabasePool, command_id: &str) -> String {
    sqlx::query_scalar::<_, String>(
        "SELECT outcome FROM installation_pair_command_receipts WHERE command_id=$1",
    )
    .bind(command_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn pos_pair_lost_ack_same_command_retry_one_charge_a0001pms() {
    fixture::with_database(6, |pos| async move {
        fixture::with_database(6, |pms| async move {
            migrate(&pos).await;
            migrate(&pms).await;
            seed_pair(&pos).await;
            seed_pair(&pms).await;
            seed_pms(&pms).await;
            seed_stays(&pms).await;
            let seen: Seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let backend = PairCommandBackend::new(
                [("holding-1".to_owned(), pms.clone())],
                owner(&pms),
                Some(local_identity()),
                BTreeMap::new(),
            )
            .with_charge_verifier(seal_key().verifying_key());
            let destination: Arc<dyn PairCommandDestination> = Arc::new(backend);
            let app = pair_command_router(destination)
                .layer(axum::middleware::from_fn_with_state(seen.clone(), record));
            let addr = serve(app).await;
            let port = addr.port();
            let receipts =
                "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1";
            let entries = "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1";
            let post = "POST /internal/installation-pairs/pair-1/commands".to_owned();

            let mut dropping = DropReply {
                inner: sealed_transport(port),
                armed: true,
            };
            let lost = run_prepare(
                &pos,
                &mut dropping,
                targeted_input("a0001pms-0001", 1500, "stay-1"),
                300,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome, "{lost:?}");
            assert!(lost.receipt.is_none());
            assert_eq!(count(&pos, receipts, "a0001pms-0001").await, 0);
            assert_eq!(count(&pms, receipts, "a0001pms-0001").await, 1);
            assert_eq!(count(&pms, entries, "a0001pms-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_a0001pms_entry(&pms, "a0001pms-0001", 1500).await;
            assert_eq!(seen_log(&seen), vec![post.clone()]);

            let mut fresh = sealed_transport(port);
            let retry = run_prepare(
                &pos,
                &mut fresh,
                targeted_input("a0001pms-0001", 1500, "stay-1"),
                400,
            )
            .await
            .unwrap();
            assert_eq!(retry.status, CommandStatus::AwaitingOutcome, "{retry:?}");
            assert!(retry.receipt.is_none());
            assert_eq!(count(&pos, receipts, "a0001pms-0001").await, 0);
            assert_eq!(count(&pms, receipts, "a0001pms-0001").await, 1);
            assert_eq!(count(&pms, entries, "a0001pms-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_a0001pms_entry(&pms, "a0001pms-0001", 1500).await;
            assert_eq!(seen_log(&seen), vec![post.clone()]);

            let verified = sender_backend(&pos, port, true)
                .verify_pair_command("pair-1", "a0001pms-0001", 500)
                .await
                .unwrap();
            assert_eq!(verified.status, CommandStatus::Confirmed, "{verified:?}");
            assert_eq!(
                verified.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(
                verified.receipt.as_ref().unwrap().command_id,
                "a0001pms-0001"
            );
            assert_eq!(count(&pos, receipts, "a0001pms-0001").await, 1);
            assert_eq!(count(&pms, receipts, "a0001pms-0001").await, 1);
            assert_eq!(count(&pms, entries, "a0001pms-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_a0001pms_entry(&pms, "a0001pms-0001", 1500).await;
            assert_eq!(
                seen_log(&seen),
                vec![
                    post.clone(),
                    "GET /internal/installation-pairs/pair-1/commands/a0001pms-0001".to_owned(),
                ]
            );
        })
        .await
    })
    .await;
}

#[tokio::test]
async fn pos_pair_submit_lost_ack_restart_one_charge_postgres() {
    fixture::with_database(6, |pos| async move {
        fixture::with_database(6, |pms| async move {
            migrate(&pos).await;
            migrate(&pms).await;
            seed_pair(&pos).await;
            seed_pair(&pms).await;
            seed_pms(&pms).await;
            seed_stays(&pms).await;
            let seen: Seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let backend = PairCommandBackend::new(
                [("holding-1".to_owned(), pms.clone())],
                owner(&pms),
                Some(local_identity()),
                BTreeMap::new(),
            )
            .with_charge_verifier(seal_key().verifying_key());
            let destination: Arc<dyn PairCommandDestination> = Arc::new(backend);
            let drops: Drops = Arc::new(std::sync::Mutex::new(DropNext::default()));
            let app = pair_command_router(destination)
                .layer(axum::middleware::from_fn_with_state(seen.clone(), record))
                .layer(axum::middleware::from_fn_with_state(drops.clone(), drop_reply));
            let addr = serve(app).await;
            let port = addr.port();
            let receipts =
                "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1";
            let entries = "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1";
            let intents = "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1";
            let post = "POST /internal/installation-pairs/pair-1/commands".to_owned();
            let get1 =
                "GET /internal/installation-pairs/pair-1/commands/pair-submit-0001".to_owned();
            let get2 =
                "GET /internal/installation-pairs/pair-1/commands/pair-submit-0002".to_owned();

            arm_drops(&drops, true, false);
            let mut lost_transport = sealed_transport(port);
            let lost = run_submit(
                &pos,
                &mut lost_transport,
                submit_request("pair-submit-0001", 1500),
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::Confirmed, "{lost:?}");
            assert_eq!(
                lost.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(lost.receipt.as_ref().unwrap().kind, "charge_to_room");
            assert_eq!(
                lost.receipt.as_ref().unwrap().command_id,
                "pair-submit-0001"
            );
            assert_eq!(seen_log(&seen), vec![post.clone(), get1.clone()]);
            assert_eq!(count(&pos, receipts, "pair-submit-0001").await, 1);
            assert_eq!(count(&pms, receipts, "pair-submit-0001").await, 1);
            assert_eq!(count(&pms, entries, "pair-submit-0001").await, 1);
            assert_eq!(count(&pos, intents, "pair-submit-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_a0001pms_entry(&pms, "pair-submit-0001", 1500).await;

            let mut fresh = sealed_transport(port);
            let repeat = run_submit(
                &pos,
                &mut fresh,
                submit_request("pair-submit-0001", 1500),
            )
            .await
            .unwrap();
            assert_eq!(repeat.status, CommandStatus::Confirmed, "{repeat:?}");
            assert_eq!(repeat.receipt, lost.receipt);
            assert_eq!(seen_log(&seen), vec![post.clone(), get1.clone()]);
            assert_eq!(count(&pos, receipts, "pair-submit-0001").await, 1);
            assert_eq!(count(&pms, receipts, "pair-submit-0001").await, 1);
            assert_eq!(count(&pms, entries, "pair-submit-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_a0001pms_entry(&pms, "pair-submit-0001", 1500).await;

            arm_drops(&drops, true, true);
            let mut lost2_transport = sealed_transport(port);
            let lost2 = run_submit(
                &pos,
                &mut lost2_transport,
                submit_request("pair-submit-0002", 2500),
            )
            .await
            .unwrap();
            assert_eq!(lost2.status, CommandStatus::AwaitingOutcome, "{lost2:?}");
            assert!(lost2.receipt.is_none());
            assert_eq!(seen_log(&seen), vec![post.clone(), get1.clone(), post.clone()]);
            assert_eq!(count(&pos, receipts, "pair-submit-0002").await, 0);
            assert_eq!(count(&pms, receipts, "pair-submit-0002").await, 1);
            assert_eq!(count(&pms, entries, "pair-submit-0002").await, 1);
            assert_eq!(count(&pos, intents, "pair-submit-0002").await, 1);
            assert_eq!(due(&pms).await, 4000);
            assert_a0001pms_entry(&pms, "pair-submit-0001", 1500).await;
            assert_a0001pms_entry(&pms, "pair-submit-0002", 2500).await;

            let verify_now = pg_now(&pos).await;
            let verified = sender_backend(&pos, port, true)
                .verify_pair_command("pair-1", "pair-submit-0002", verify_now)
                .await
                .unwrap();
            assert_eq!(verified.status, CommandStatus::Confirmed, "{verified:?}");
            assert_eq!(verified.held, None, "{verified:?}");
            assert_eq!(
                verified.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(
                verified.receipt.as_ref().unwrap().command_id,
                "pair-submit-0002"
            );
            assert_eq!(
                seen_log(&seen),
                vec![post.clone(), get1.clone(), post.clone(), get2.clone()]
            );
            assert_eq!(count(&pos, receipts, "pair-submit-0002").await, 1);
            assert_eq!(count(&pms, receipts, "pair-submit-0002").await, 1);
            assert_eq!(count(&pms, entries, "pair-submit-0002").await, 1);
            assert_eq!(due(&pms).await, 4000);
            assert_a0001pms_entry(&pms, "pair-submit-0001", 1500).await;
            assert_a0001pms_entry(&pms, "pair-submit-0002", 2500).await;

            let mut fresh = sealed_transport(port);
            let repeat2 = run_submit(
                &pos,
                &mut fresh,
                submit_request("pair-submit-0002", 2500),
            )
            .await
            .unwrap();
            assert_eq!(repeat2.status, CommandStatus::Confirmed, "{repeat2:?}");
            assert_eq!(repeat2.receipt, verified.receipt);
            assert_eq!(
                seen_log(&seen),
                vec![post.clone(), get1.clone(), post.clone(), get2.clone()]
            );
            assert_eq!(count(&pos, receipts, "pair-submit-0002").await, 1);
            assert_eq!(count(&pms, receipts, "pair-submit-0002").await, 1);
            assert_eq!(count(&pos, receipts, "pair-submit-0001").await, 1);
            assert_eq!(count(&pms, receipts, "pair-submit-0001").await, 1);
            assert_eq!(count(&pos, intents, "pair-submit-0002").await, 1);
            assert_eq!(count(&pms, entries, "pair-submit-0002").await, 1);
            assert_eq!(due(&pms).await, 4000);
            assert_a0001pms_entry(&pms, "pair-submit-0001", 1500).await;
            assert_a0001pms_entry(&pms, "pair-submit-0002", 2500).await;

            let restarted = sender_backend(&pos, port, true);
            let again_now = pg_now(&pos).await;
            let again = restarted
                .verify_pair_command("pair-1", "pair-submit-0002", again_now)
                .await
                .unwrap();
            assert_eq!(again.status, CommandStatus::Confirmed, "{again:?}");
            assert_eq!(again.held, None, "{again:?}");
            assert_eq!(again.receipt, verified.receipt);
            assert_eq!(
                seen_log(&seen),
                vec![post.clone(), get1.clone(), post.clone(), get2.clone()]
            );
            assert_eq!(count(&pos, receipts, "pair-submit-0002").await, 1);
            assert_eq!(count(&pms, receipts, "pair-submit-0002").await, 1);
            assert_eq!(count(&pos, receipts, "pair-submit-0001").await, 1);
            assert_eq!(count(&pms, receipts, "pair-submit-0001").await, 1);
            assert_eq!(count(&pms, entries, "pair-submit-0001").await, 1);
            assert_eq!(count(&pms, entries, "pair-submit-0002").await, 1);
            assert_eq!(due(&pms).await, 4000);
            assert_a0001pms_entry(&pms, "pair-submit-0001", 1500).await;
            assert_a0001pms_entry(&pms, "pair-submit-0002", 2500).await;
            assert_eq!(
                stored_receipt_outcome(&pos, "pair-submit-0001").await,
                "confirmed"
            );
            assert_eq!(
                stored_receipt_outcome(&pms, "pair-submit-0001").await,
                "confirmed"
            );
            assert_eq!(
                stored_receipt_outcome(&pos, "pair-submit-0002").await,
                "confirmed"
            );
            assert_eq!(
                stored_receipt_outcome(&pms, "pair-submit-0002").await,
                "confirmed"
            );
        })
        .await
    })
    .await;
}

#[tokio::test]
async fn pos_pair_fresh_http_replay_awaiting_get_only_postgres() {
    fixture::with_database(6, |pos| async move {
        fixture::with_database(6, |pms| async move {
            migrate(&pos).await;
            migrate(&pms).await;
            seed_pair(&pos).await;
            seed_pair(&pms).await;
            seed_pms(&pms).await;
            seed_stays(&pms).await;
            let seen: Seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let backend = PairCommandBackend::new(
                [("holding-1".to_owned(), pms.clone())],
                owner(&pms),
                Some(local_identity()),
                BTreeMap::new(),
            )
            .with_charge_verifier(seal_key().verifying_key());
            let destination: Arc<dyn PairCommandDestination> = Arc::new(backend);
            let drops: Drops = Arc::new(std::sync::Mutex::new(DropNext::default()));
            let app = pair_command_router(destination)
                .layer(axum::middleware::from_fn_with_state(seen.clone(), record))
                .layer(axum::middleware::from_fn_with_state(drops.clone(), drop_reply));
            let addr = serve(app).await;
            let port = addr.port();
            let receipts =
                "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1";
            let entries = "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1";
            let intents = "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1";
            let post = "POST /internal/installation-pairs/pair-1/commands".to_owned();
            let get =
                "GET /internal/installation-pairs/pair-1/commands/exit-next-0001".to_owned();

            arm_drops(&drops, true, true);
            let mut lost_transport = sealed_transport(port);
            let lost = run_submit(
                &pos,
                &mut lost_transport,
                submit_request("exit-next-0001", 1500),
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome, "{lost:?}");
            assert!(lost.receipt.is_none());
            assert_eq!(seen_log(&seen), vec![post.clone()]);
            assert_eq!(count(&pos, receipts, "exit-next-0001").await, 0);
            assert_eq!(count(&pms, receipts, "exit-next-0001").await, 1);
            assert_eq!(count(&pms, entries, "exit-next-0001").await, 1);
            assert_eq!(count(&pos, intents, "exit-next-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);

            let mut wrong_authority = submit_authority();
            wrong_authority.user_id = UserId::new("user-2").unwrap();
            let mut wrong_fresh = sealed_transport(port);
            let denied = submit_pos_room_charge(
                &pos,
                &mut wrong_fresh,
                &wrong_authority,
                &submit_request("exit-next-0001", 1500),
            )
            .await
            .unwrap_err();
            assert_eq!(denied.code, "INSTALLATION_PAIR_NOT_FOUND");
            assert_eq!(seen_log(&seen), vec![post.clone()]);
            assert_eq!(count(&pos, receipts, "exit-next-0001").await, 0);
            assert_eq!(count(&pms, entries, "exit-next-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);

            let mut fresh = sealed_transport(port);
            let replayed = submit_pos_room_charge(
                &pos,
                &mut fresh,
                &submit_authority(),
                &submit_request("exit-next-0001", 1500),
            )
            .await
            .unwrap();
            assert_eq!(replayed.status, CommandStatus::Confirmed, "{replayed:?}");
            assert_eq!(
                replayed.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(
                replayed.receipt.as_ref().unwrap().command_id,
                "exit-next-0001"
            );
            assert_eq!(replayed.receipt.as_ref().unwrap().kind, "charge_to_room");
            assert_eq!(seen_log(&seen), vec![post.clone(), get.clone()]);
            assert_eq!(count(&pos, receipts, "exit-next-0001").await, 1);
            assert_eq!(count(&pms, receipts, "exit-next-0001").await, 1);
            assert_eq!(count(&pms, entries, "exit-next-0001").await, 1);
            assert_eq!(count(&pos, intents, "exit-next-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);

            let mut again = sealed_transport(port);
            let repeat = submit_pos_room_charge(
                &pos,
                &mut again,
                &submit_authority(),
                &submit_request("exit-next-0001", 1500),
            )
            .await
            .unwrap();
            assert_eq!(repeat.status, CommandStatus::Confirmed, "{repeat:?}");
            assert_eq!(repeat.receipt, replayed.receipt);
            assert_eq!(seen_log(&seen), vec![post.clone(), get.clone()]);
            assert_eq!(count(&pos, receipts, "exit-next-0001").await, 1);
            assert_eq!(count(&pms, entries, "exit-next-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
        })
        .await
    })
    .await;
}

#[tokio::test]
async fn pos_pair_out_of_order_receipts_preserve_terminal_charges_postgres() {
    fixture::with_database(6, |pos| async move {
        fixture::with_database(6, |pms| async move {
            migrate(&pos).await;
            migrate(&pms).await;
            seed_pair(&pos).await;
            seed_pair(&pms).await;
            seed_pms(&pms).await;
            seed_stays(&pms).await;
            let seen: Seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let backend = PairCommandBackend::new(
                [("holding-1".to_owned(), pms.clone())],
                owner(&pms),
                Some(local_identity()),
                BTreeMap::new(),
            )
            .with_charge_verifier(seal_key().verifying_key());
            let destination: Arc<dyn PairCommandDestination> = Arc::new(backend);
            let app = pair_command_router(destination)
                .layer(axum::middleware::from_fn_with_state(seen.clone(), record));
            let addr = serve(app).await;
            let port = addr.port();
            let receipts =
                "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1";
            let entries =
                "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1";
            let intents = "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1";
            let post = "POST /internal/installation-pairs/pair-1/commands".to_owned();
            let get_a =
                "GET /internal/installation-pairs/pair-1/commands/ooo-0001".to_owned();
            let get_b =
                "GET /internal/installation-pairs/pair-1/commands/ooo-0002".to_owned();

            let mut dropping_a = DropReply {
                inner: sealed_transport(port),
                armed: true,
            };
            let lost_a = run_prepare(
                &pos,
                &mut dropping_a,
                targeted_input("ooo-0001", 1500, "stay-1"),
                300,
            )
            .await
            .unwrap();
            assert_eq!(lost_a.status, CommandStatus::AwaitingOutcome, "{lost_a:?}");
            assert!(lost_a.receipt.is_none());
            assert_eq!(count(&pos, receipts, "ooo-0001").await, 0);
            assert_eq!(count(&pms, receipts, "ooo-0001").await, 1);
            assert_eq!(count(&pms, entries, "ooo-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_eq!(seen_log(&seen), vec![post.clone()]);

            let mut dropping_b = DropReply {
                inner: sealed_transport(port),
                armed: true,
            };
            let lost_b = run_prepare(
                &pos,
                &mut dropping_b,
                targeted_input("ooo-0002", 2500, "stay-1"),
                400,
            )
            .await
            .unwrap();
            assert_eq!(lost_b.status, CommandStatus::AwaitingOutcome, "{lost_b:?}");
            assert!(lost_b.receipt.is_none());
            assert_eq!(count(&pos, receipts, "ooo-0001").await, 0);
            assert_eq!(count(&pos, receipts, "ooo-0002").await, 0);
            assert_eq!(count(&pms, receipts, "ooo-0002").await, 1);
            assert_eq!(count(&pms, entries, "ooo-0002").await, 1);
            assert_eq!(due(&pms).await, 4000);
            assert_eq!(seen_log(&seen), vec![post.clone(), post.clone()]);

            let verified_b = sender_backend(&pos, port, true)
                .verify_pair_command("pair-1", "ooo-0002", 500)
                .await
                .unwrap();
            assert_eq!(verified_b.status, CommandStatus::Confirmed, "{verified_b:?}");
            assert_eq!(
                verified_b.receipt.as_ref().unwrap().command_id,
                "ooo-0002"
            );
            assert_eq!(
                verified_b.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(count(&pos, receipts, "ooo-0002").await, 1);
            assert_eq!(count(&pos, receipts, "ooo-0001").await, 0);
            assert_eq!(count(&pos, intents, "ooo-0001").await, 1);
            assert_eq!(count(&pos, intents, "ooo-0002").await, 1);
            assert_eq!(count(&pms, entries, "ooo-0001").await, 1);
            assert_eq!(count(&pms, entries, "ooo-0002").await, 1);
            assert_eq!(due(&pms).await, 4000);
            assert_eq!(seen_log(&seen), vec![post.clone(), post.clone(), get_b.clone()]);

            let verified_a = sender_backend(&pos, port, true)
                .verify_pair_command("pair-1", "ooo-0001", 600)
                .await
                .unwrap();
            assert_eq!(verified_a.status, CommandStatus::Confirmed, "{verified_a:?}");
            assert_eq!(
                verified_a.receipt.as_ref().unwrap().command_id,
                "ooo-0001"
            );
            assert_eq!(
                verified_a.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(count(&pos, receipts, "ooo-0001").await, 1);
            assert_eq!(count(&pos, receipts, "ooo-0002").await, 1);
            assert_eq!(count(&pms, entries, "ooo-0001").await, 1);
            assert_eq!(count(&pms, entries, "ooo-0002").await, 1);
            assert_a0001pms_entry(&pms, "ooo-0001", 1500).await;
            assert_a0001pms_entry(&pms, "ooo-0002", 2500).await;
            assert_eq!(due(&pms).await, 4000);
            assert_eq!(
                seen_log(&seen),
                vec![post.clone(), post.clone(), get_b.clone(), get_a.clone()]
            );

            let again_b = sender_backend(&pos, port, true)
                .verify_pair_command("pair-1", "ooo-0002", 700)
                .await
                .unwrap();
            assert_eq!(again_b.status, CommandStatus::Confirmed, "{again_b:?}");
            assert_eq!(
                again_b.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(
                seen_log(&seen),
                vec![post.clone(), post.clone(), get_b.clone(), get_a.clone()]
            );
            assert_eq!(count(&pos, receipts, "ooo-0002").await, 1);
            assert_eq!(count(&pms, entries, "ooo-0002").await, 1);
            assert_eq!(due(&pms).await, 4000);

            let mut fresh = sealed_transport(port);
            let mismatch = run_prepare(
                &pos,
                &mut fresh,
                targeted_input("ooo-0001", 1400, "stay-1"),
                800,
            )
            .await
            .unwrap();
            assert_eq!(mismatch.status, CommandStatus::Conflicted, "{mismatch:?}");
            assert_eq!(
                seen_log(&seen),
                vec![post.clone(), post.clone(), get_b.clone(), get_a.clone()]
            );
            assert_eq!(count(&pos, receipts, "ooo-0001").await, 1);
            assert_eq!(count(&pms, entries, "ooo-0001").await, 1);
            assert_a0001pms_entry(&pms, "ooo-0001", 1500).await;
            assert_eq!(due(&pms).await, 4000);

            let mut fresh = sealed_transport(port);
            let repeat_b = run_prepare(
                &pos,
                &mut fresh,
                targeted_input("ooo-0002", 2500, "stay-1"),
                900,
            )
            .await
            .unwrap();
            assert_eq!(repeat_b.status, CommandStatus::Confirmed, "{repeat_b:?}");
            assert_eq!(
                repeat_b.receipt.as_ref().unwrap().command_id,
                "ooo-0002"
            );
            assert_eq!(
                repeat_b.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(
                seen_log(&seen),
                vec![post.clone(), post.clone(), get_b.clone(), get_a.clone()]
            );
            assert_eq!(count(&pos, intents, "ooo-0001").await, 1);
            assert_eq!(count(&pos, intents, "ooo-0002").await, 1);
            assert_eq!(count(&pos, receipts, "ooo-0001").await, 1);
            assert_eq!(count(&pos, receipts, "ooo-0002").await, 1);
            assert_eq!(count(&pms, entries, "ooo-0001").await, 1);
            assert_eq!(count(&pms, entries, "ooo-0002").await, 1);
            assert_a0001pms_entry(&pms, "ooo-0001", 1500).await;
            assert_a0001pms_entry(&pms, "ooo-0002", 2500).await;
            assert_eq!(due(&pms).await, 4000);

            let stored_a: String = sqlx::query_scalar(
                "SELECT outcome FROM installation_pair_command_receipts WHERE command_id='ooo-0001'",
            )
            .fetch_one(pos.raw())
            .await
            .unwrap();
            assert_eq!(stored_a, "confirmed");
            let stored_b: String = sqlx::query_scalar(
                "SELECT outcome FROM installation_pair_command_receipts WHERE command_id='ooo-0002'",
            )
            .fetch_one(pos.raw())
            .await
            .unwrap();
            assert_eq!(stored_b, "confirmed");
            let peer_a: String = sqlx::query_scalar(
                "SELECT outcome FROM installation_pair_command_receipts WHERE command_id='ooo-0001'",
            )
            .fetch_one(pms.raw())
            .await
            .unwrap();
            assert_eq!(peer_a, "confirmed");
        })
        .await
    })
    .await;
}

#[tokio::test]
async fn pos_pair_foreign_issuer_cannot_resolve_pending_receipt_via_another_server_postgres() {
    fixture::with_database(6, |pos| async move {
        fixture::with_database(6, |pms| async move {
            migrate(&pos).await;
            migrate(&pms).await;
            seed_pair(&pos).await;
            seed_pair(&pms).await;
            seed_pms(&pms).await;
            seed_stays(&pms).await;
            let seen: Seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let backend = PairCommandBackend::new(
                [("holding-1".to_owned(), pms.clone())],
                owner(&pms),
                Some(local_identity()),
                BTreeMap::new(),
            )
            .with_charge_verifier(seal_key().verifying_key());
            let destination: Arc<dyn PairCommandDestination> = Arc::new(backend);
            let app = pair_command_router(destination)
                .layer(axum::middleware::from_fn_with_state(seen.clone(), record));
            let addr = serve(app).await;
            let port = addr.port();
            let receipts =
                "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1";
            let entries =
                "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1";
            let post = "POST /internal/installation-pairs/pair-1/commands".to_owned();
            let get =
                "GET /internal/installation-pairs/pair-1/commands/foreign-0001".to_owned();

            let mut dropping = DropReply {
                inner: sealed_transport(port),
                armed: true,
            };
            let lost = run_prepare(
                &pos,
                &mut dropping,
                targeted_input("foreign-0001", 1500, "stay-1"),
                300,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome, "{lost:?}");
            assert!(lost.receipt.is_none());
            assert_eq!(count(&pos, receipts, "foreign-0001").await, 0);
            assert_eq!(count(&pms, receipts, "foreign-0001").await, 1);
            assert_eq!(count(&pms, entries, "foreign-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_eq!(seen_log(&seen), vec![post.clone()]);

            let foreign_identity = PairInstallationIdentity {
                installation_id: "install-z".to_owned(),
                ..source_identity()
            };
            let foreign = PairCommandBackend::new(
                [("holding-1".to_owned(), pos.clone())],
                Arc::new(DeniedPairCommandOwner),
                Some(foreign_identity),
                BTreeMap::from([(
                    "pair-1".to_owned(),
                    PairPeerDestination::new(format!("http://127.0.0.1:{port}")),
                )]),
            )
            .with_charge_sealant(PairEnvelopeSealant { key: seal_key() })
            .with_source_registry(source_registry());
            let unresolved = foreign
                .verify_pair_command("pair-1", "foreign-0001", 400)
                .await
                .unwrap();
            assert_eq!(
                unresolved.status,
                CommandStatus::AwaitingOutcome,
                "{unresolved:?}"
            );
            assert!(unresolved.receipt.is_none());
            assert_eq!(count(&pos, receipts, "foreign-0001").await, 0);
            assert_eq!(count(&pms, receipts, "foreign-0001").await, 1);
            assert_eq!(count(&pms, entries, "foreign-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_eq!(seen_log(&seen), vec![post.clone(), get.clone()]);

            let verified = sender_backend(&pos, port, true)
                .verify_pair_command("pair-1", "foreign-0001", 500)
                .await
                .unwrap();
            assert_eq!(verified.status, CommandStatus::Confirmed, "{verified:?}");
            assert_eq!(
                verified.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(
                verified.receipt.as_ref().unwrap().command_id,
                "foreign-0001"
            );
            assert_eq!(count(&pos, receipts, "foreign-0001").await, 1);
            assert_eq!(count(&pms, entries, "foreign-0001").await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_eq!(seen_log(&seen), vec![post.clone(), get.clone(), get]);
        })
        .await
    })
    .await;
}

fn historical_legacy_id(operation: &str) -> String {
    use sha2::Digest;
    let preimage = format!(
        "pair-1\ncompany-1\nholding-1\nnorth\nuser-1\ninstall-a\npos\ncharge_to_room\ncharge\n{operation}"
    );
    format!(
        "pos-room-charge-{}",
        sha2::Sha256::digest(preimage.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    )
}

#[tokio::test]
async fn pos_pair_historical_legacy_id_restart_lost_ack_no_second_send_postgres() {
    fixture::with_database(6, |pos| async move {
        fixture::with_database(6, |pms| async move {
            migrate(&pos).await;
            migrate(&pms).await;
            seed_pair(&pos).await;
            seed_pair(&pms).await;
            seed_pms(&pms).await;
            seed_stays(&pms).await;
            let seen: Seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let backend = PairCommandBackend::new(
                [("holding-1".to_owned(), pms.clone())],
                owner(&pms),
                Some(local_identity()),
                BTreeMap::new(),
            )
            .with_charge_verifier(seal_key().verifying_key());
            let destination: Arc<dyn PairCommandDestination> = Arc::new(backend);
            let app = pair_command_router(destination)
                .layer(axum::middleware::from_fn_with_state(seen.clone(), record));
            let addr = serve(app).await;
            let port = addr.port();
            let receipts =
                "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1";
            let entries =
                "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1";
            let intents = "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1";
            let operation = "sale-op-hist-0001";
            let legacy = historical_legacy_id(operation);
            let post = "POST /internal/installation-pairs/pair-1/commands".to_owned();
            let get = format!("GET /internal/installation-pairs/pair-1/commands/{legacy}");

            let mut dropping = DropReply {
                inner: sealed_transport(port),
                armed: true,
            };
            let lost = run_prepare(
                &pos,
                &mut dropping,
                targeted_input(&legacy, 1500, "stay-1"),
                300,
            )
            .await
            .unwrap();
            assert_eq!(lost.status, CommandStatus::AwaitingOutcome, "{lost:?}");
            assert!(lost.receipt.is_none());
            assert_eq!(count(&pos, receipts, &legacy).await, 0);
            assert_eq!(count(&pms, receipts, &legacy).await, 1);
            assert_eq!(count(&pms, entries, &legacy).await, 1);
            assert_eq!(count(&pos, intents, &legacy).await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_a0001pms_entry(&pms, &legacy, 1500).await;
            assert_eq!(seen_log(&seen), vec![post.clone()]);

            seed_binding(&pos, &legacy).await;

            let mut request = submit_request("hist-retry-0001", 1500);
            request.sale_operation_id = Some(operation.to_owned());
            let mut fresh = sealed_transport(port);
            let adopted = submit_pos_room_charge(
                &pos,
                &mut fresh,
                &submit_authority(),
                &request,
            )
            .await
            .unwrap();
            assert_eq!(adopted.status, CommandStatus::Confirmed, "{adopted:?}");
            assert_eq!(adopted.command_id, legacy);
            assert_eq!(
                adopted.receipt.as_ref().unwrap().command_id,
                legacy
            );
            assert_eq!(
                adopted.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(adopted.receipt.as_ref().unwrap().kind, "charge_to_room");
            assert_eq!(seen_log(&seen), vec![post.clone(), get.clone()]);
            assert_eq!(count(&pos, receipts, &legacy).await, 1);
            assert_eq!(count(&pms, receipts, &legacy).await, 1);
            assert_eq!(count(&pms, entries, &legacy).await, 1);
            assert_eq!(count(&pos, intents, &legacy).await, 1);
            assert_eq!(count(&pos, intents, "hist-retry-0001").await, 0);
            assert_eq!(due(&pms).await, 1500);
            assert_a0001pms_entry(&pms, &legacy, 1500).await;
            assert_eq!(
                stored_receipt_outcome(&pos, &legacy).await,
                "confirmed"
            );

            let mut again_transport = sealed_transport(port);
            let repeat = submit_pos_room_charge(
                &pos,
                &mut again_transport,
                &submit_authority(),
                &request,
            )
            .await
            .unwrap();
            assert_eq!(repeat.status, CommandStatus::Confirmed, "{repeat:?}");
            assert_eq!(repeat.command_id, legacy);
            assert_eq!(repeat.receipt, adopted.receipt);
            assert_eq!(seen_log(&seen), vec![post.clone(), get.clone()]);
            assert_eq!(count(&pos, receipts, &legacy).await, 1);
            assert_eq!(count(&pms, entries, &legacy).await, 1);
            assert_eq!(count(&pos, intents, &legacy).await, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_a0001pms_entry(&pms, &legacy, 1500).await;

            let mut rotated_authority = submit_authority();
            rotated_authority.branch_id = RecordId::new("south").unwrap();
            rotated_authority.user_id = UserId::new("user-2").unwrap();
            let mut rotated_request = submit_request("hist-retry-rotated-0001", 1500);
            rotated_request.sale_operation_id = Some(operation.to_owned());
            let mut rotated_transport = sealed_transport(port);
            let rotated = submit_pos_room_charge(
                &pos,
                &mut rotated_transport,
                &rotated_authority,
                &rotated_request,
            )
            .await
            .unwrap();
            assert_eq!(rotated.status, CommandStatus::Confirmed, "{rotated:?}");
            assert_eq!(rotated.command_id, legacy);
            assert_eq!(rotated.receipt, adopted.receipt);
            assert_eq!(
                rotated.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(seen_log(&seen), vec![post.clone(), get.clone()]);
            assert_eq!(count(&pos, receipts, &legacy).await, 1);
            assert_eq!(count(&pms, receipts, &legacy).await, 1);
            assert_eq!(count(&pms, entries, &legacy).await, 1);
            assert_eq!(count(&pos, intents, &legacy).await, 1);
            assert_eq!(count(&pos, intents, "hist-retry-rotated-0001").await, 0);
            let total_intents: i64 =
                sqlx::query_scalar("SELECT count(*) FROM installation_pair_commands")
                    .fetch_one(pos.raw())
                    .await
                    .unwrap();
            assert_eq!(total_intents, 1);
            assert_eq!(due(&pms).await, 1500);
            assert_a0001pms_entry(&pms, &legacy, 1500).await;

            let mut distinct_request = submit_request("hist-distinct-0001", 1500);
            distinct_request.sale_operation_id = Some("sale-op-hist-0002".to_owned());
            let mut distinct_transport = sealed_transport(port);
            let distinct = submit_pos_room_charge(
                &pos,
                &mut distinct_transport,
                &rotated_authority,
                &distinct_request,
            )
            .await
            .unwrap();
            assert_eq!(distinct.status, CommandStatus::Confirmed, "{distinct:?}");
            assert_ne!(distinct.command_id, legacy);
            assert_eq!(
                distinct.receipt.as_ref().unwrap().command_id,
                distinct.command_id
            );
            assert_eq!(
                distinct.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(distinct.receipt.as_ref().unwrap().kind, "charge_to_room");
            assert_eq!(seen_log(&seen), vec![post.clone(), get.clone(), post.clone()]);
            assert_eq!(count(&pos, receipts, &distinct.command_id).await, 1);
            assert_eq!(count(&pms, receipts, &distinct.command_id).await, 1);
            assert_eq!(count(&pms, entries, &legacy).await, 1);
            assert_eq!(count(&pms, entries, &distinct.command_id).await, 1);
            assert_eq!(count(&pos, intents, &distinct.command_id).await, 1);
            let total_intents: i64 =
                sqlx::query_scalar("SELECT count(*) FROM installation_pair_commands")
                    .fetch_one(pos.raw())
                    .await
                    .unwrap();
            assert_eq!(total_intents, 2);
            assert_eq!(due(&pms).await, 3000);
            assert_a0001pms_entry(&pms, &legacy, 1500).await;
            assert_a0001pms_entry(&pms, &distinct.command_id, 1500).await;
        })
        .await
    })
    .await;
}

#[tokio::test]
async fn pos_pair_different_user_cannot_resume_queued_command_postgres() {
    fixture::with_database(6, |pos| async move {
        fixture::with_database(6, |pms| async move {
            migrate(&pos).await;
            migrate(&pms).await;
            seed_pair(&pos).await;
            seed_pair(&pms).await;
            seed_pms(&pms).await;
            seed_stays(&pms).await;
            let seen: Seen = Arc::new(std::sync::Mutex::new(Vec::new()));
            let backend = PairCommandBackend::new(
                [("holding-1".to_owned(), pms.clone())],
                owner(&pms),
                Some(local_identity()),
                BTreeMap::new(),
            )
            .with_charge_verifier(seal_key().verifying_key());
            let destination: Arc<dyn PairCommandDestination> = Arc::new(backend);
            let drops: Drops = Arc::new(std::sync::Mutex::new(DropNext::default()));
            let app = pair_command_router(destination)
                .layer(axum::middleware::from_fn_with_state(seen.clone(), record))
                .layer(axum::middleware::from_fn_with_state(drops.clone(), drop_reply));
            let addr = serve(app).await;
            let port = addr.port();
            let queued_id = "user-enqueue-0001";
            let fresh_id = "user-enqueue-0002";
            let intents = "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1";
            let receipts =
                "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1";
            let entries =
                "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1";
            let granted_binding = "SELECT count(*) FROM installation_pair_command_callers WHERE command_id=$1 AND user_id='user-1'";
            let foreign_binding = "SELECT count(*) FROM installation_pair_command_callers WHERE command_id=$1 AND user_id='user-2'";
            let post = "POST /internal/installation-pairs/pair-1/commands".to_owned();

            arm_drops(&drops, true, true);
            let mut lost_transport = sealed_transport(port);
            let queued = run_submit(
                &pos,
                &mut lost_transport,
                submit_request(queued_id, 1500),
            )
            .await
            .unwrap();
            assert_eq!(queued.status, CommandStatus::AwaitingOutcome, "{queued:?}");
            assert!(queued.receipt.is_none());
            assert_eq!(seen_log(&seen), vec![post.clone()]);
            assert_eq!(count(&pos, intents, queued_id).await, 1);
            assert_eq!(count(&pos, receipts, queued_id).await, 0);
            assert_eq!(count(&pms, entries, queued_id).await, 1);
            assert_eq!(count(&pos, granted_binding, queued_id).await, 1);
            assert_eq!(count(&pos, foreign_binding, queued_id).await, 0);
            assert_eq!(due(&pms).await, 1500);

            let mut other_authority = submit_authority();
            other_authority.user_id = UserId::new("user-2").unwrap();
            let mut other_transport = sealed_transport(port);
            let denied = submit_pos_room_charge(
                &pos,
                &mut other_transport,
                &other_authority,
                &submit_request(queued_id, 1500),
            )
            .await
            .unwrap_err();
            assert_eq!(denied.code, "INSTALLATION_PAIR_NOT_FOUND");
            assert_eq!(seen_log(&seen), vec![post.clone()]);
            assert_eq!(count(&pos, intents, queued_id).await, 1);
            assert_eq!(count(&pos, receipts, queued_id).await, 0);
            assert_eq!(count(&pms, entries, queued_id).await, 1);
            assert_eq!(count(&pos, granted_binding, queued_id).await, 1);
            assert_eq!(count(&pos, foreign_binding, queued_id).await, 0);
            assert_eq!(due(&pms).await, 1500);

            let mut transport = sealed_transport(port);
            let admitted = run_submit(
                &pos,
                &mut transport,
                submit_request(fresh_id, 1500),
            )
            .await
            .unwrap();
            assert_eq!(admitted.status, CommandStatus::Confirmed, "{admitted:?}");
            assert_eq!(
                admitted.receipt.as_ref().unwrap().command_id,
                fresh_id
            );
            assert_eq!(admitted.receipt.as_ref().unwrap().kind, "charge_to_room");
            assert_eq!(
                admitted.receipt.as_ref().unwrap().outcome,
                ReceiptOutcome::Confirmed
            );
            assert_eq!(seen_log(&seen), vec![post.clone(), post]);
            assert_eq!(count(&pos, intents, fresh_id).await, 1);
            assert_eq!(count(&pos, receipts, fresh_id).await, 1);
            assert_eq!(count(&pms, entries, fresh_id).await, 1);
            assert_eq!(count(&pos, granted_binding, fresh_id).await, 1);
            assert_eq!(count(&pos, foreign_binding, fresh_id).await, 0);
            assert_eq!(due(&pms).await, 3000);
        })
        .await
    })
    .await;
}
