#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_identity_access_server::public::field_sharing::{
    AppGrantBatch, AppGrantChange, CommandEnvelope, CommandReceipt, CommandTarget, DecidePair,
    FieldAccess,
    FieldAccessGrant, FieldClass, FieldDisposition, FieldSharingError, FieldSharingKey,
    FieldSharingPolicy, InstallationId, InstallationPair, PairCommandRepository, PairDirection,
    PgFieldSharing, ProjectedField, ProposePair, ReceiptOutcome, SharingDisposition,
    apply_pair_app_grant_batch, command_payload_hash_targeted, decide_installation_pair,
    pair_app_grant_revision, propose_installation_pair,
};
use erpx_identity_access_server::public::permission_catalog::{
    PermissionAvailability, PermissionCatalog, PermissionEdition, PermissionMetadata,
    PermissionNamespace,
};
use erpx_platform_composition::pair_command_transport::{
    PairCommandOwner, PairInstallationIdentity, PairSenderIdentity,
    execute_pair_command_destination, lookup_pair_command_destination,
};
use erpx_platform_composition::pair_pms_owner::{PmsPairChargeTarget, PmsPairCommandOwner};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, MigrationTrack, PgTransactionError, PgUnitOfWork, TransactionOptions,
    load_migrations, migrate_database,
};
use erpx_pms_server::public::guest_account::PmsGuestAccountActor;
use erpx_pms_server::public::room_board::PmsBoardActor;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, HoldingId, RecordId, UserId};
use serde_json::json;
use std::sync::Arc;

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
    PermissionCatalog::new(vec![permission("pos.read")]).unwrap()
}

fn business_code(error: &FieldSharingError) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(error) => panic!("unexpected persistence failure: {error}"),
    }
}

fn cmd_key() -> FieldSharingKey {
    FieldSharingKey {
        app_id: "pos".to_owned(),
        module_id: "pos".to_owned(),
        record_type: "room_charge".to_owned(),
        field_id: "room_charge.amount".to_owned(),
    }
}

async fn migrate(pool: &DatabasePool) {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations/postgres");
    let migrations = load_migrations(&root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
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
    sqlx::query(
        "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) VALUES('stay-1','property-1','stay',$1,1,1)",
    )
    .bind(json!({ "guestAccountId": "account-1", "state": "in_house" }).to_string())
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn run_propose(pool: &DatabasePool, input: ProposePair) -> Result<InstallationPair, FieldSharingError> {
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

async fn run_decide(pool: &DatabasePool, input: DecidePair) -> Result<InstallationPair, FieldSharingError> {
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
            permission_ids: vec!["pos.read".to_owned()],
            expected_version: 0,
        }],
        idempotency_key: "cmd-grant-key-0001".to_owned(),
    };
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(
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
        .unwrap();
}

async fn seed_policies(pool: &DatabasePool) {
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
        fresh_until: Some(2_000_000),
    }];
    let grants = vec![FieldAccessGrant {
        key: cmd_key(),
        access: FieldAccess {
            disposition: FieldDisposition::Ranged { min: 0, max: 100_000 },
            can_read: true,
            can_write: true,
            can_export: true,
        },
    }];
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let policies = policies.clone();
                let grants = grants.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    repository.save_field_sharing_policies(&policies, &grants).await
                })
            },
        )
        .await
        .unwrap();
}

fn actor() -> PmsGuestAccountActor {
    PmsGuestAccountActor {
        board: PmsBoardActor {
            user_id: "user".into(),
            company_id: "company-1".into(),
            branch_id: Some("north".into()),
            department_id: None,
            permissions: vec!["pms.read".into(), "pms.cashier".into()],
            modules: vec!["pms".into()],
            expires_at: 9_007_199_254_740_991,
        },
        assignment_id: "assignment-1".into(),
        role: "cashier".into(),
        revision: 1,
        assignment_version: 1,
    }
}

fn owner(pool: &DatabasePool) -> Arc<PmsPairCommandOwner> {
    Arc::new(PmsPairCommandOwner::new(
        pool.clone(),
        CompanyId::new("company-1").unwrap(),
        actor(),
        PmsPairChargeTarget {
            property_id: "property-1".into(),
            account_id: "account-1".into(),
            stay_id: "stay-1".into(),
            description: "POS room charge".into(),
        },
    ))
}

fn envelope(command_id: &str, company: &str, amount: i64) -> CommandEnvelope {
    let fields = vec![ProjectedField {
        key: cmd_key(),
        value: amount,
        masked: false,
    }];
    let target = Some(CommandTarget {
        property_id: "property-1".to_owned(),
        account_id: "account-1".to_owned(),
        stay_id: "stay-1".to_owned(),
    });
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
        prepared_at: 200,
        fields,
        target,
    }
}

fn sender() -> PairSenderIdentity {
    PairSenderIdentity {
        installation_id: "install-a".to_owned(),
        fingerprint: "c".repeat(64),
        public_key: None,
    }
}

fn bad_sender() -> PairSenderIdentity {
    PairSenderIdentity {
        installation_id: "install-b".to_owned(),
        fingerprint: "c".repeat(64),
        public_key: None,
    }
}

fn local() -> PairInstallationIdentity {
    PairInstallationIdentity {
        installation_id: "install-b".to_owned(),
        fingerprint: fingerprint(),
        public_key: "d".repeat(64),
    }
}

async fn run_execute(
    pool: &DatabasePool,
    owner: Arc<PmsPairCommandOwner>,
    sender: PairSenderIdentity,
    envelope: CommandEnvelope,
    now: i64,
) -> Result<CommandReceipt, FieldSharingError> {
    PgUnitOfWork::new(pool.clone())
        .run::<CommandReceipt, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let owner = owner.clone();
                let sender = sender.clone();
                let envelope = envelope.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    let local = local();
                    execute_pair_command_destination(
                        &mut repository,
                        &*owner,
                        &sender,
                        Some(&local),
                        "pair-1",
                        &envelope,
                        now,
                    )
                    .await
                })
            },
        )
        .await
}

async fn run_lookup(
    pool: &DatabasePool,
    sender: PairSenderIdentity,
    command_id: &str,
) -> Result<Option<CommandReceipt>, FieldSharingError> {
    let command_id = command_id.to_owned();
    PgUnitOfWork::new(pool.clone())
        .run::<Option<CommandReceipt>, BusinessError, _>(
            TransactionOptions::default(),
            move |connection| {
                let sender = sender.clone();
                let command_id = command_id.clone();
                Box::pin(async move {
                    let mut repository = PgFieldSharing::new(connection);
                    let local = local();
                    lookup_pair_command_destination(
                        &mut repository,
                        &sender,
                        Some(&local),
                        "pair-1",
                        &command_id,
                    )
                    .await
                })
            },
        )
        .await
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

async fn entries(pool: &DatabasePool, source_key: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1",
    )
    .bind(source_key)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

async fn pair_rows(pool: &DatabasePool, command_id: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1",
    )
    .bind(command_id)
    .fetch_one(pool.raw())
    .await
    .unwrap()
}

#[tokio::test]
async fn pair_room_charge_executes_once_replays_and_denies() {
    fixture::with_database(4, |pool| async move {
        migrate(&pool).await;
        seed_pms(&pool).await;
        run_propose(&pool, propose()).await.unwrap();
        run_decide(&pool, decide()).await.unwrap();
        seed_grant(&pool).await;
        seed_policies(&pool).await;
        let owner = owner(&pool);

        let missing = run_lookup(&pool, sender(), "pair-room-charge-0001")
            .await
            .unwrap();
        assert_eq!(missing, None);
        assert_eq!(pair_rows(&pool, "pair-room-charge-0001").await, 0);
        assert_eq!(due(&pool).await, 0);

        let command = envelope("pair-room-charge-0001", "company-1", 1500);
        let rejected = run_execute(&pool, owner.clone(), bad_sender(), command.clone(), 250).await;
        assert_eq!(
            business_code(&rejected.unwrap_err()),
            "INSTALLATION_FINGERPRINT_MISMATCH"
        );
        assert_eq!(pair_rows(&pool, "pair-room-charge-0001").await, 0);
        assert_eq!(entries(&pool, "pair-room-charge-0001").await, 0);
        assert_eq!(due(&pool).await, 0);

        let foreign = envelope("pair-room-charge-0002", "company-2", 1500);
        let denied = run_execute(&pool, owner.clone(), sender(), foreign, 260)
            .await
            .unwrap();
        assert_eq!(denied.outcome, ReceiptOutcome::Denied);
        assert_eq!(
            denied.reason.as_deref(),
            Some("CROSS_COMPANY_PAIRING_FORBIDDEN")
        );
        assert_eq!(entries(&pool, "pair-room-charge-0002").await, 0);
        assert_eq!(due(&pool).await, 0);

        let receipt = run_execute(&pool, owner.clone(), sender(), command.clone(), 300)
            .await
            .unwrap();
        assert_eq!(receipt.outcome, ReceiptOutcome::Confirmed);
        assert_eq!(receipt.reason, None);
        assert_eq!(receipt.kind, "charge_to_room");
        assert_eq!(due(&pool).await, 1500);
        assert_eq!(entries(&pool, "pair-room-charge-0001").await, 1);

        let replayed = run_execute(&pool, owner.clone(), sender(), command.clone(), 400)
            .await
            .unwrap();
        assert_eq!(replayed, receipt);
        assert_eq!(due(&pool).await, 1500);
        assert_eq!(entries(&pool, "pair-room-charge-0001").await, 1);

        let changed = envelope("pair-room-charge-0001", "company-1", 2000);
        let (outcome, reason) = owner.execute(&changed).await;
        assert_eq!(outcome, ReceiptOutcome::Conflicted);
        assert_eq!(reason.as_deref(), Some("PAIR_COMMAND_CONFLICTED"));
        assert_eq!(due(&pool).await, 1500);
        assert_eq!(entries(&pool, "pair-room-charge-0001").await, 1);

        let (outcome, reason) = owner.execute(&command).await;
        assert_eq!(outcome, ReceiptOutcome::Confirmed);
        assert_eq!(reason, None);
        assert_eq!(due(&pool).await, 1500);

        let found = run_lookup(&pool, sender(), "pair-room-charge-0001")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(found, receipt);
    })
    .await;
}
