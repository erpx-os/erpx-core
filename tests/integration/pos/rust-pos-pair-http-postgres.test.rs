#![allow(dead_code)]
#[path = "../../support/rust-account-revocation.rs"]
mod account;
#[path = "../../support/rust-postgres.rs"]
mod pgfix;

use account::fixture as cred;
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use erpx_identity_access_server::public::field_sharing::{
    apply_pair_app_grant_batch, decide_installation_pair, pair_app_grant_revision,
    propose_installation_pair, AppGrantBatch, AppGrantChange, FieldAccess, FieldAccessGrant,
    FieldClass, FieldDisposition, FieldSharingKey, FieldSharingPolicy, InstallationId,
    PairDirection, PgFieldSharing, ProposePair, DecidePair, SharingDisposition,
};
use erpx_identity_access_server::public::permission_catalog::{
    PermissionAvailability, PermissionCatalog, PermissionEdition, PermissionMetadata,
    PermissionNamespace,
};
use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use erpx_platform_composition::pair_command_transport::handshake_auth::HandshakeSigner;
use erpx_platform_composition::pair_command_transport::{
    pair_command_router, pair_handshake_router, DeniedPairCommandOwner, PairCommandBackend,
    PairCommandDestination, PairEnvelopeSealant, PairHandshakeProposeWire,
    PairInstallationIdentity, PairPeerDestination,
};
use erpx_platform_composition::pair_pms_owner::{PmsPairCommandOwner, PmsPairTenant};
use erpx_platform_composition::pair_pos_verify::{
    pos_pair_status_router, PosPairVerifyBackend, PosPairVerifyTarget,
};
use erpx_platform_composition::private_development_api::{
    pos_pair_submit_router, PosPairSubmitState,
};
use erpx_platform_runtime_server::public::postgres::{
    load_migrations, migrate_database, DatabasePool, MigrationTrack, PgUnitOfWork,
    TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, HoldingId, RecordId, UserId};
use erpx_pms_server::public::guest_account::PmsGuestAccountActor;
use erpx_pms_server::public::room_board::PmsBoardActor;
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn revision() -> String {
    "a".repeat(64)
}

fn pair_id() -> RecordId {
    RecordId::new("pair-1").unwrap()
}

fn pms_config() -> String {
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
    let root = std::path::Path::new("/Users/fluke/Desktop/Work/erpx/migrations/postgres");
    let migrations = load_migrations(root, MigrationTrack::HoldingWrite)
        .await
        .unwrap();
    migrate_database(pool, MigrationTrack::HoldingWrite, &migrations)
        .await
        .unwrap();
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

async fn seed_pair(pool: &DatabasePool) {
    let propose = ProposePair {
        id: pair_id(),
        holding_id: HoldingId::new("h001").unwrap(),
        company_id: CompanyId::new("company").unwrap(),
        initiator_company_id: CompanyId::new("company").unwrap(),
        peer_company_id: CompanyId::new("company").unwrap(),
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
    };
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = propose.clone();
            Box::pin(async move {
                let mut repository = PgFieldSharing::new(connection);
                propose_installation_pair(&mut repository, input).await
            })
        })
        .await
        .unwrap();
    let decide = DecidePair {
        approver_person_id: "person-peer".to_owned(),
        approver_user_id: UserId::new("user-peer").unwrap(),
        peer_fingerprint: "b".repeat(64),
        peer_grant_revision: revision(),
        expected_version: 1,
    };
    PgUnitOfWork::new(pool.clone())
        .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let input = decide.clone();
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
        key: FieldSharingKey {
            app_id: "pos".to_owned(),
            module_id: "pos".to_owned(),
            record_type: "room_charge".to_owned(),
            field_id: "room_charge.amount".to_owned(),
        },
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
        "INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at) VALUES('property-1','company','north','Hotel property-1','2026-11-04','open',$1,1,'maker',1)",
    )
    .bind(pms_config())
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

fn pms_actor() -> PmsGuestAccountActor {
    PmsGuestAccountActor {
        board: PmsBoardActor {
            user_id: "user".into(),
            company_id: "company".into(),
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
            CompanyId::new("company").unwrap(),
            PmsPairTenant::new(pool.clone(), pms_actor(), "POS room charge".into()),
        )]))
        .unwrap(),
    )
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

fn seal_key() -> erpx_catalog::SealKey {
    erpx_catalog::SealKey::from_seed(&[7u8; 32]).unwrap()
}

type Seen = Arc<Mutex<Vec<String>>>;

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

async fn serve(app: axum::Router) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind test server");
    let port = listener.local_addr().expect("test server addr").port();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    port
}

async fn read_http_message(
    stream: &mut tokio::net::TcpStream,
) -> std::io::Result<Option<Vec<u8>>> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        let n = stream.read(&mut byte).await?;
        if n == 0 {
            return Ok(if head.is_empty() { None } else { Some(head) });
        }
        head.push(byte[0]);
        if head.len() > 262_144 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "head too large",
            ));
        }
        if head.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&head).to_lowercase();
    let mut length = 0usize;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; length];
    if length > 0 {
        stream.read_exact(&mut body).await?;
    }
    head.extend_from_slice(&body);
    Ok(Some(head))
}

async fn serve_proxy(destination_port: u16, drop_next: Arc<AtomicUsize>) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind proxy");
    let port = listener.local_addr().expect("proxy addr").port();
    tokio::spawn(async move {
        loop {
            let Ok((mut client, _)) = listener.accept().await else {
                continue;
            };
            let drop_next = drop_next.clone();
            tokio::spawn(async move {
                let mut upstream =
                    match tokio::net::TcpStream::connect(("127.0.0.1", destination_port)).await {
                        Ok(stream) => stream,
                        Err(_) => return,
                    };
                loop {
                    let Ok(Some(request)) = read_http_message(&mut client).await else {
                        return;
                    };
                    if upstream.write_all(&request).await.is_err() {
                        return;
                    }
                    let Ok(Some(response)) = read_http_message(&mut upstream).await else {
                        return;
                    };
                    if drop_next.load(Ordering::SeqCst) > 0 {
                        drop_next.fetch_sub(1, Ordering::SeqCst);
                        return;
                    }
                    if client.write_all(&response).await.is_err() {
                        return;
                    }
                }
            });
        }
    });
    port
}

async fn http_request(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: &str,
) -> (u16, serde_json::Value) {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect harness server");
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nhost: acme.example.test\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    request.push_str("\r\n");
    request.push_str(body);
    tokio::time::timeout(
        std::time::Duration::from_secs(30),
        stream.write_all(request.as_bytes()),
    )
    .await
    .expect("write timeout")
    .expect("write request");
    let mut raw = Vec::new();
    tokio::time::timeout(std::time::Duration::from_secs(30), stream.read_to_end(&mut raw))
        .await
        .expect("read timeout")
        .expect("read response");
    let text = String::from_utf8_lossy(&raw).into_owned();
    let status: u16 = text
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let json_text = text
        .split("\r\n\r\n")
        .nth(1)
        .unwrap_or("")
        .trim()
        .to_owned();
    let value: serde_json::Value = serde_json::from_str(&json_text).unwrap_or(serde_json::Value::Null);
    (status, value)
}

async fn count(pool: &DatabasePool, sql: &'static str, id: &str) -> i64 {
    sqlx::query_scalar::<_, i64>(sql)
        .bind(id)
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

struct Checks {
    lines: Vec<String>,
    failed: usize,
}

impl Checks {
    fn check(&mut self, case: &str, label: &str, ok: bool, detail: String) {
        if !ok {
            self.failed += 1;
        }
        let line = format!(
            "CASE {case} {} {label} :: {detail}",
            if ok { "PASS" } else { "FAIL" }
        );
        println!("{line}");
        self.lines.push(line);
    }
}

struct Actor {
    token: String,
    assignment: String,
    revision: i64,
    version: i64,
}

fn submit_headers(actor: &Actor, key: Option<&str>) -> Vec<(&'static str, String)> {
    let mut headers = vec![
        ("origin", "https://acme.example.test".to_owned()),
        (
            "cookie",
            format!("__Host-erpx-product={}", actor.token),
        ),
        ("x-erpx-context-company", "company".to_owned()),
        ("x-erpx-context-assignment", actor.assignment.clone()),
        ("x-erpx-context-revision", actor.revision.to_string()),
        (
            "x-erpx-context-assignment-version",
            actor.version.to_string(),
        ),
        ("x-erpx-workspace-branch", "main".to_owned()),
    ];
    if let Some(key) = key {
        headers.push(("idempotency-key", key.to_owned()));
    }
    headers
}

fn status_headers(actor: &Actor) -> Vec<(&'static str, String)> {
    vec![
        (
            "cookie",
            format!("__Host-erpx-product={}", actor.token),
        ),
        ("x-erpx-context-company", "company".to_owned()),
        ("x-erpx-workspace-branch", "main".to_owned()),
    ]
}

fn submit_body(command_id: &str, amount_minor: i64) -> String {
    json!({
        "command_id": command_id,
        "pair_id": "pair-1",
        "amount_minor": amount_minor,
        "property_id": "property-1",
        "stay_id": "stay-1",
        "account_id": "account-1"
    })
    .to_string()
}

const RECEIPTS: &str =
    "SELECT count(*) FROM installation_pair_command_receipts WHERE command_id=$1";
const ENTRIES: &str =
    "SELECT count(*) FROM pms_records WHERE kind='entry' AND data_json::jsonb->>'sourceKey'=$1";
const INTENTS: &str = "SELECT count(*) FROM installation_pair_commands WHERE command_id=$1";
const PAIRS: &str = "SELECT count(*) FROM installation_pairs WHERE id=$1";
const PAIRS_ACTIVE: &str =
    "SELECT count(*) FROM installation_pairs WHERE id=$1 AND state='active'";
const POST_PATH: &str = "POST /internal/installation-pairs/pair-1/commands";

async fn seed_actor(
    pool: &DatabasePool,
    user: &str,
    session_id: &str,
    assignment: &str,
    role: &str,
    modules: &str,
    now: i64,
) {
    sqlx::query(
        "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES($1,$2,$3,$4,'company',$5,$6,1,'holding')",
    )
    .bind(assignment)
    .bind(user)
    .bind(role)
    .bind(modules)
    .bind(now - 1000)
    .bind(now + 3_600_000)
    .execute(pool.raw())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES($1,$2,'company',$3,1,1,$4,$5)",
    )
    .bind(session_id)
    .bind(user)
    .bind(assignment)
    .bind(now + 3_600_000)
    .bind(now)
    .execute(pool.raw())
    .await
    .unwrap();
}

async fn run_cases(system: account::System, pms: DatabasePool, checks: Arc<Mutex<Checks>>) {
    let pos = system.holdings[0].clone();
    migrate(&pos).await;
    migrate(&pms).await;
    let now = system.scenario.clock.now().get();
    let maker_central = account::login(&system, "a@example.test", None).await;
    let maker = account::child(&system, &maker_central, account::ACME).await;
    let reviewer_central = account::login(&system, "b@example.test", None).await;
    let reviewer = account::child(&system, &reviewer_central, account::ACME).await;
    sqlx::raw_sql(
        "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status) VALUES('company','company','acme','Synthetic Acme',NULL,'company',NULL,'active'),('branch-1','branch','main','Main branch','company','company',NULL,'active'),('branch-2','branch','west','West branch','company','company',NULL,'active'); \
         INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_pos_pair','POS pair cashier',false,1,'active'),('*','pos_read_role','POS read only',false,1,'active'); \
         INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_pos_pair',1,'[\"pos.sell\",\"pos.read\",\"module.pos.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0),('*','pos_read_role',1,'[\"pos.read\",\"module.pos.read\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0)",
    )
    .execute(pos.raw())
    .await
    .unwrap();
    seed_actor(
        &pos,
        "fixture-a",
        &maker.result.session_id,
        "pos-assign-a",
        "custom_pos_pair",
        "[\"pos\"]",
        now,
    )
    .await;
    seed_actor(
        &pos,
        "fixture-b",
        &reviewer.result.session_id,
        "pos-assign-b",
        "pos_read_role",
        "[\"pos\"]",
        now,
    )
    .await;
    seed_pair(&pos).await;
    seed_pair(&pms).await;
    seed_pms(&pms).await;

    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let destination_backend = PairCommandBackend::new(
        [("h001".to_owned(), pms.clone())],
        owner(&pms),
        Some(local_identity()),
        BTreeMap::new(),
    )
    .with_charge_verifier(seal_key().verifying_key());
    let destination: Arc<dyn PairCommandDestination> = Arc::new(destination_backend);
    let destination_app = pair_command_router(destination)
        .layer(axum::middleware::from_fn_with_state(seen.clone(), record));
    let destination_port = serve(destination_app).await;
    let drop_next = Arc::new(AtomicUsize::new(0));
    let proxy_port = serve_proxy(destination_port, drop_next.clone()).await;

    let policy = Arc::new(cred::account::policy());
    let authorizer = Arc::new(
        HoldingWorkAuthorizer::new(
            system.control.clone(),
            pos.clone(),
            HoldingId::new("h001").unwrap(),
            cred::account::policy(),
            system.scenario.clock.clone(),
            cred::account::holding_registry(),
        )
        .unwrap(),
    );
    let source_backend = Arc::new(
        PairCommandBackend::new(
            [("h001".to_owned(), pos.clone())],
            Arc::new(DeniedPairCommandOwner),
            Some(source_identity()),
            BTreeMap::from([(
                "pair-1".to_owned(),
                PairPeerDestination::new(format!("http://127.0.0.1:{proxy_port}")),
            )]),
        )
        .with_charge_sealant(PairEnvelopeSealant {
            key: seal_key(),
        }),
    );
    let verify_backend = Arc::new(PosPairVerifyBackend::new(
        BTreeMap::from([("h001".to_owned(), pos.clone())]),
        source_backend.clone(),
    ));
    let submit_router = pos_pair_submit_router(PosPairSubmitState {
        authorizer: authorizer.clone(),
        policy: policy.clone(),
        backend: source_backend.clone(),
        pool: pos.clone(),
        holding_id: HoldingId::new("h001").unwrap(),
        local_installation_id: InstallationId::new("install-a").unwrap(),
    });
    let status_router = pos_pair_status_router(
        verify_backend,
        vec![PosPairVerifyTarget {
            host: "acme.example.test".to_owned(),
            holding_id: HoldingId::new("h001").unwrap(),
            authorizer: authorizer.clone(),
        }],
        policy.clone(),
        Arc::new(FinanceJournalReadScopeHeaders),
    )
    .unwrap();
    let app = submit_router.merge(status_router);
    let port = serve(app).await;

    let cashier = Actor {
        token: maker.token.expose().to_owned(),
        assignment: "pos-assign-a".to_owned(),
        revision: 1,
        version: 1,
    };
    let outsider = Actor {
        token: reviewer.token.expose().to_owned(),
        assignment: "pos-assign-b".to_owned(),
        revision: 1,
        version: 1,
    };
    let ck = |case: &str, label: &str, ok: bool, detail: String| {
        checks.lock().unwrap().check(case, label, ok, detail);
    };

    let (status, value) = http_request(
        port,
        "POST",
        "/pos/room-charges",
        &submit_headers(&cashier, Some("cmd-a")),
        &submit_body("cmd-a", 1500),
    )
    .await;
    ck(
        "a",
        "http-submit-confirms",
        status == 200
            && value["command_id"] == "cmd-a"
            && value["status"] == "confirmed"
            && !value["receipt"].is_null(),
        format!("http={status} body={value}"),
    );
    ck(
        "a",
        "exactly-one-destination-post",
        seen_log(&seen) == vec![POST_PATH.to_owned()],
        format!("{:?}", seen_log(&seen)),
    );
    ck(
        "a",
        "receipts-and-entry-once",
        count(&pos, RECEIPTS, "cmd-a").await == 1
            && count(&pms, RECEIPTS, "cmd-a").await == 1
            && count(&pms, ENTRIES, "cmd-a").await == 1
            && due(&pms).await == 1500,
        format!(
            "pos_receipts={} pms_receipts={} entries={} due={}",
            count(&pos, RECEIPTS, "cmd-a").await,
            count(&pms, RECEIPTS, "cmd-a").await,
            count(&pms, ENTRIES, "cmd-a").await,
            due(&pms).await
        ),
    );

    let (status, value) = http_request(
        port,
        "GET",
        "/api/v1/pos/pair-commands/pair-1/cmd-a/status",
        &status_headers(&cashier),
        "",
    )
    .await;
    ck(
        "a",
        "http-status-confirms-no-new-traffic",
        status == 200
            && value["commandId"] == "cmd-a"
            && value["status"] == "confirmed"
            && seen_log(&seen) == vec![POST_PATH.to_owned()],
        format!("http={status} body={value} log={:?}", seen_log(&seen)),
    );

    let gate = |case: &'static str,
                label: &'static str,
                headers: Vec<(&'static str, String)>,
                command_id: &'static str,
                want_status: u16,
                want_code: &'static str| {
        let seen_before = seen_log(&seen);
        let seen = seen.clone();
        let checks = checks.clone();
        let pos = pos.clone();
        let pms = pms.clone();
        async move {
            let (status, value) = http_request(
                port,
                "POST",
                "/pos/room-charges",
                &headers,
                &submit_body(command_id, 1500),
            )
            .await;
            let code = value["error"]["code"].as_str().unwrap_or("");
            let ok = status == want_status
                && (want_code.is_empty() || code == want_code)
                && seen_log(&seen) == seen_before
                && count(&pos, INTENTS, command_id).await == 0
                && count(&pms, ENTRIES, command_id).await == 0;
            checks.lock().unwrap().check(
                case,
                label,
                ok,
                format!("http={status} code={code} body={value} log={:?}", seen_log(&seen)),
            );
        }
    };

    let mut wrong_origin = submit_headers(&cashier, Some("cmd-g1"));
    wrong_origin[0] = ("origin", "https://evil.example.test".to_owned());
    gate("g1", "wrong-origin-rejected", wrong_origin, "cmd-g1", 403, "ORIGIN_FORBIDDEN").await;
    gate(
        "g2",
        "missing-idempotency-key-rejected",
        submit_headers(&cashier, None),
        "cmd-g2",
        422,
        "IDEMPOTENCY_KEY_REQUIRED",
    )
    .await;
    gate(
        "g3",
        "wrong-idempotency-key-rejected",
        submit_headers(&cashier, Some("cmd-other")),
        "cmd-g3",
        422,
        "IDEMPOTENCY_KEY_REQUIRED",
    )
    .await;
    let mut no_branch = submit_headers(&cashier, Some("cmd-g4"));
    no_branch.retain(|(name, _)| *name != "x-erpx-workspace-branch");
    gate("g4", "missing-branch-rejected", no_branch, "cmd-g4", 403, "POS_SCOPE_REQUIRED").await;
    let mut with_department = submit_headers(&cashier, Some("cmd-g5"));
    with_department.push(("x-erpx-workspace-department", "ops".to_owned()));
    gate(
        "g5",
        "department-header-rejected",
        with_department,
        "cmd-g5",
        403,
        "POS_SCOPE_REQUIRED",
    )
    .await;
    gate(
        "g6",
        "unauthorized-actor-denied",
        submit_headers(&outsider, Some("cmd-g6")),
        "cmd-g6",
        403,
        "PERMISSION_REQUIRED",
    )
    .await;

    drop_next.store(1, Ordering::SeqCst);
    let (status, value) = http_request(
        port,
        "POST",
        "/pos/room-charges",
        &submit_headers(&cashier, Some("cmd-b")),
        &submit_body("cmd-b", 2500),
    )
    .await;
    ck(
        "b",
        "dropped-reply-submit-confirms-by-lookup",
        status == 200
            && value["command_id"] == "cmd-b"
            && value["status"] == "confirmed"
            && !value["receipt"].is_null(),
        format!("http={status} body={value}"),
    );
    ck(
        "b",
        "destination-applied-once-despite-drop",
        count(&pms, ENTRIES, "cmd-b").await == 1
            && count(&pms, RECEIPTS, "cmd-b").await == 1
            && count(&pos, RECEIPTS, "cmd-b").await == 1
            && due(&pms).await == 4000
            && seen_log(&seen)
                == vec![
                    POST_PATH.to_owned(),
                    POST_PATH.to_owned(),
                    "GET /internal/installation-pairs/pair-1/commands/cmd-b".to_owned(),
                ],
        format!(
            "entries={} pms_receipts={} pos_receipts={} due={} log={:?}",
            count(&pms, ENTRIES, "cmd-b").await,
            count(&pms, RECEIPTS, "cmd-b").await,
            count(&pos, RECEIPTS, "cmd-b").await,
            due(&pms).await,
            seen_log(&seen)
        ),
    );

    let (status, value) = http_request(
        port,
        "GET",
        "/api/v1/pos/pair-commands/pair-1/cmd-b/status",
        &status_headers(&cashier),
        "",
    )
    .await;
    let expected_b: Vec<String> = vec![
        POST_PATH.to_owned(),
        POST_PATH.to_owned(),
        "GET /internal/installation-pairs/pair-1/commands/cmd-b".to_owned(),
    ];
    ck(
        "b",
        "status-only-recovery-zero-second-post",
        status == 200 && value["status"] == "confirmed" && !value["receipt"].is_null() && seen_log(&seen) == expected_b,
        format!("http={status} body={value} log={:?}", seen_log(&seen)),
    );
    ck(
        "b",
        "receipt-persisted-entry-once",
        count(&pos, RECEIPTS, "cmd-b").await == 1
            && count(&pms, ENTRIES, "cmd-b").await == 1
            && due(&pms).await == 4000,
        format!(
            "pos_receipts={} entries={} due={}",
            count(&pos, RECEIPTS, "cmd-b").await,
            count(&pms, ENTRIES, "cmd-b").await,
            due(&pms).await
        ),
    );

    let (status, value) = http_request(
        port,
        "GET",
        "/api/v1/pos/pair-commands/pair-1/cmd-b/status",
        &status_headers(&cashier),
        "",
    )
    .await;
    ck(
        "b",
        "repeat-status-no-traffic",
        status == 200 && value["status"] == "confirmed" && seen_log(&seen) == expected_b,
        format!("http={status} body={value} log={:?}", seen_log(&seen)),
    );

    let (status, value) = http_request(
        port,
        "GET",
        "/api/v1/pos/pair-commands/pair-1/cmd-b/status",
        &status_headers(&outsider),
        "",
    )
    .await;
    ck(
        "e",
        "http-status-unauthorized-denied",
        status == 404
            && value["error"]["code"] == "INSTALLATION_PAIR_NOT_FOUND"
            && seen_log(&seen) == expected_b,
        format!("http={status} body={value} log={:?}", seen_log(&seen)),
    );

    let peer_signer = HandshakeSigner::from_seed(
        [7u8; 32],
        "install-b",
        HoldingId::new("h001").unwrap(),
        CompanyId::new("company").unwrap(),
    )
    .unwrap();
    let initiator_signer = HandshakeSigner::from_seed(
        [3u8; 32],
        "install-a",
        HoldingId::new("h001").unwrap(),
        CompanyId::new("company").unwrap(),
    )
    .unwrap();
    let handshake_backend = Arc::new(
        PairCommandBackend::new(
            [("h001".to_owned(), pms.clone())],
            Arc::new(DeniedPairCommandOwner),
            Some(PairInstallationIdentity {
                installation_id: "install-b".to_owned(),
                fingerprint: peer_signer.fingerprint(),
                public_key: peer_signer.public_key_hex(),
            }),
            BTreeMap::new(),
        )
        .with_handshake_signer(peer_signer.clone()),
    );
    let handshake_port = serve(pair_handshake_router(handshake_backend)).await;
    let handshake_now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0);
    let mut stale = PairHandshakeProposeWire {
        pair_id: "pair-stale".to_owned(),
        initiator_installation_id: initiator_signer.installation_id().to_owned(),
        initiator_public_key: initiator_signer.public_key_hex(),
        initiator_fingerprint: initiator_signer.fingerprint(),
        initiator_person_id: "person-initiator".to_owned(),
        initiator_user_id: "user-initiator".to_owned(),
        peer_installation_id: peer_signer.installation_id().to_owned(),
        peer_fingerprint: peer_signer.fingerprint(),
        holding_id: "h001".to_owned(),
        company_id: "company".to_owned(),
        agreement_ref: "agreement-1".to_owned(),
        grant_revision: revision(),
        proposed_at: handshake_now - 3000,
        expires_at: handshake_now - 1,
        signed_at_ms: handshake_now - 2000,
        signature: String::new(),
    };
    stale.signature = initiator_signer.sign_propose(&stale).unwrap();
    let (status, value) = http_request(
        handshake_port,
        "POST",
        "/internal/installation-pairs/handshake/propose",
        &[
            ("x-erpx-installation-id", "install-a".to_owned()),
            (
                "x-erpx-installation-fingerprint",
                initiator_signer.fingerprint(),
            ),
            (
                "x-erpx-installation-public-key",
                initiator_signer.public_key_hex(),
            ),
        ],
        &serde_json::to_string(&stale).unwrap(),
    )
    .await;
    ck(
        "h1",
        "stale-handshake-expired-rejected",
        status == 409
            && value["reason_code"] == "INSTALLATION_PAIR_EXPIRED"
            && value["pair_id"] == "pair-stale"
            && count(&pms, PAIRS, "pair-stale").await == 0
            && count(&pos, PAIRS, "pair-stale").await == 0
            && seen_log(&seen) == expected_b,
        format!("http={status} body={value} log={:?}", seen_log(&seen)),
    );

    for pool in [pos.clone(), pms.clone()] {
        sqlx::query("UPDATE installation_pairs SET expires_at=1000,updated_at=400 WHERE id='pair-1'")
            .execute(pool.raw())
            .await
            .unwrap();
    }
    gate(
        "h2",
        "expired-pair-after-valid-selection-rejected",
        submit_headers(&cashier, Some("cmd-h2")),
        "cmd-h2",
        409,
        "INSTALLATION_PAIR_EXPIRED",
    )
    .await;
    for pool in [pos.clone(), pms.clone()] {
        sqlx::query("UPDATE installation_pairs SET expires_at=NULL,updated_at=401 WHERE id='pair-1'")
            .execute(pool.raw())
            .await
            .unwrap();
    }
    for pool in [pos.clone(), pms.clone()] {
        sqlx::query(
            "UPDATE installation_pairs SET state='suspended',version=version+1,updated_at=402 WHERE id='pair-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }
    gate(
        "h3",
        "suspended-pair-after-valid-selection-rejected",
        submit_headers(&cashier, Some("cmd-h3")),
        "cmd-h3",
        409,
        "INSTALLATION_PAIR_SUSPENDED",
    )
    .await;
    for pool in [pos.clone(), pms.clone()] {
        sqlx::query(
            "UPDATE installation_pairs SET state='active',version=version+1,updated_at=403 WHERE id='pair-1'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }
    let (status, value) = http_request(
        port,
        "POST",
        "/pos/room-charges",
        &submit_headers(&cashier, Some("cmd-c")),
        &submit_body("cmd-c", 500),
    )
    .await;
    let mut expected_c = expected_b.clone();
    expected_c.push(POST_PATH.to_owned());
    ck(
        "h3",
        "happy-fixture-preserved-after-rejections",
        status == 200
            && value["status"] == "confirmed"
            && count(&pos, PAIRS_ACTIVE, "pair-1").await == 1
            && count(&pms, PAIRS_ACTIVE, "pair-1").await == 1
            && count(&pms, ENTRIES, "cmd-c").await == 1
            && due(&pms).await == 4500
            && seen_log(&seen) == expected_c,
        format!("http={status} body={value} log={:?}", seen_log(&seen)),
    );

    let mut wrong_branch_submit = submit_headers(&cashier, Some("cmd-a"));
    for (name, value) in &mut wrong_branch_submit {
        if *name == "x-erpx-workspace-branch" {
            *value = "west".to_owned();
        }
    }
    let (status, value) = http_request(
        port,
        "POST",
        "/pos/room-charges",
        &wrong_branch_submit,
        &submit_body("cmd-a", 1500),
    )
    .await;
    ck(
        "s1",
        "scope-mismatch-submit-never-finalizes",
        status == 404
            && value["error"]["code"] == "INSTALLATION_PAIR_NOT_FOUND"
            && seen_log(&seen) == expected_c
            && count(&pos, RECEIPTS, "cmd-a").await == 1
            && count(&pms, RECEIPTS, "cmd-a").await == 1
            && count(&pms, ENTRIES, "cmd-a").await == 1
            && due(&pms).await == 4500,
        format!("http={status} body={value} log={:?}", seen_log(&seen)),
    );

    let (status, value) = http_request(
        port,
        "POST",
        "/pos/room-charges",
        &submit_headers(&cashier, Some("cmd-a")),
        &submit_body("cmd-a", 9999),
    )
    .await;
    ck(
        "s2",
        "wrong-amount-replay-never-finalizes",
        status == 503
            && value["error"]["code"] == "PAIR_DESTINATION_UNAVAILABLE"
            && value["status"] != "confirmed"
            && seen_log(&seen) == expected_c
            && count(&pos, RECEIPTS, "cmd-a").await == 1
            && count(&pms, RECEIPTS, "cmd-a").await == 1
            && count(&pms, ENTRIES, "cmd-a").await == 1
            && due(&pms).await == 4500,
        format!("http={status} body={value} log={:?}", seen_log(&seen)),
    );

    let mut wrong_branch_status = status_headers(&cashier);
    for (name, value) in &mut wrong_branch_status {
        if *name == "x-erpx-workspace-branch" {
            *value = "west".to_owned();
        }
    }
    let (status, value) = http_request(
        port,
        "GET",
        "/api/v1/pos/pair-commands/pair-1/cmd-a/status",
        &wrong_branch_status,
        "",
    )
    .await;
    ck(
        "s3",
        "scope-mismatch-status-never-finalizes",
        status == 404
            && value["error"]["code"] == "INSTALLATION_PAIR_NOT_FOUND"
            && seen_log(&seen) == expected_c
            && count(&pms, ENTRIES, "cmd-a").await == 1
            && due(&pms).await == 4500,
        format!("http={status} body={value} log={:?}", seen_log(&seen)),
    );

    let (status, value) = http_request(
        port,
        "GET",
        "/api/v1/pos/pair-commands/pair-1/cmd-a/status",
        &status_headers(&cashier),
        "",
    )
    .await;
    ck(
        "s4",
        "original-order-still-confirms-once",
        status == 200
            && value["commandId"] == "cmd-a"
            && value["status"] == "confirmed"
            && !value["receipt"].is_null()
            && seen_log(&seen) == expected_c
            && count(&pos, RECEIPTS, "cmd-a").await == 1
            && count(&pms, ENTRIES, "cmd-a").await == 1
            && due(&pms).await == 4500,
        format!("http={status} body={value} log={:?}", seen_log(&seen)),
    );

    drop_next.store(2, Ordering::SeqCst);
    let (status, value) = http_request(
        port,
        "POST",
        "/pos/room-charges",
        &submit_headers(&cashier, Some("cmd-b2")),
        &submit_body("cmd-b2", 600),
    )
    .await;
    let mut expected_b2 = expected_c.clone();
    expected_b2.push(POST_PATH.to_owned());
    expected_b2.push("GET /internal/installation-pairs/pair-1/commands/cmd-b2".to_owned());
    ck(
        "b2",
        "lost-dispatch-and-lookup-stay-awaiting",
        status == 200
            && value["command_id"] == "cmd-b2"
            && value["status"] == "awaiting_outcome"
            && value["receipt"].is_null()
            && count(&pos, RECEIPTS, "cmd-b2").await == 0
            && count(&pms, RECEIPTS, "cmd-b2").await == 1
            && count(&pms, ENTRIES, "cmd-b2").await == 1
            && due(&pms).await == 5100
            && seen_log(&seen) == expected_b2,
        format!(
            "http={status} body={value} pos_receipts={} pms_receipts={} entries={} due={} log={:?}",
            count(&pos, RECEIPTS, "cmd-b2").await,
            count(&pms, RECEIPTS, "cmd-b2").await,
            count(&pms, ENTRIES, "cmd-b2").await,
            due(&pms).await,
            seen_log(&seen)
        ),
    );

    let (status, value) = http_request(
        port,
        "GET",
        "/api/v1/pos/pair-commands/pair-1/cmd-b2/status",
        &status_headers(&cashier),
        "",
    )
    .await;
    expected_b2.push("GET /internal/installation-pairs/pair-1/commands/cmd-b2".to_owned());
    ck(
        "b2",
        "status-reconciliation-confirms-without-second-charge",
        status == 200
            && value["commandId"] == "cmd-b2"
            && value["status"] == "confirmed"
            && !value["receipt"].is_null()
            && count(&pos, RECEIPTS, "cmd-b2").await == 1
            && count(&pms, RECEIPTS, "cmd-b2").await == 1
            && count(&pms, ENTRIES, "cmd-b2").await == 1
            && due(&pms).await == 5100
            && seen_log(&seen) == expected_b2,
        format!(
            "http={status} body={value} pos_receipts={} pms_receipts={} entries={} due={} log={:?}",
            count(&pos, RECEIPTS, "cmd-b2").await,
            count(&pms, RECEIPTS, "cmd-b2").await,
            count(&pms, ENTRIES, "cmd-b2").await,
            due(&pms).await,
            seen_log(&seen)
        ),
    );
}

#[tokio::test]
async fn pos_pair_http_gates_and_status_only_recovery() {
    assert!(
        std::env::var("ERPX_TEST_ADMIN_URL").is_ok(),
        "ERPX_TEST_ADMIN_URL required; refusing vacuous run"
    );
    let checks = Arc::new(Mutex::new(Checks {
        lines: Vec::new(),
        failed: 0,
    }));
    let outer = checks.clone();
    account::with_system(|system| async move {
        let inner = outer.clone();
        pgfix::with_database(6, |pms| async move {
            run_cases(system, pms, inner).await;
        })
        .await;
    })
    .await;
    let ck = checks.lock().unwrap();
    assert_eq!(ck.failed, 0, "{:?}", ck.lines);
    assert_eq!(ck.lines.len(), 26, "{:?}", ck.lines);
}
