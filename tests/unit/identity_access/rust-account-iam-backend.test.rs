#[path = "../../support/rust-account.rs"]
mod fixture;
use axum::http::{HeaderName, HeaderValue};
use erpx_identity_access_server::public::account_entry_http::{
    AccountEntryFuture, AccountIamBackend, AccountIamCommand, AccountIamRequest, IamSessionPort,
    PgAccountIamBackend,
};
use erpx_identity_access_server::public::account_security::{
    AccountMfaRepository, AccountSecurity, AccountSecurityRepository, MfaEnrollment, MfaVerified,
    RevokeSecurity, RevokedSecurity, SecurityFamily, SecuritySeed,
};
use erpx_identity_access_server::public::native_lane_45::SessionRow;
use erpx_identity_access_server::public::recovery::{
    ActiveRow, EmergencyAccess, RecoveryCommands, RecoveryInput, RecoveryRegistry, RecoveryTarget,
};
use erpx_identity_access_server::public::{
    AccountFuture, DeviceProof, RequestAudience, SystemAuthenticationSecrets,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<Vec<String>>>;

const ACCOUNT_HOST: &str = "account.example.test";
const HOLDING_HOST: &str = "acme.example.test";
const ACCOUNT_ORIGIN: &str = "https://account.example.test";
const HOLDING_ORIGIN: &str = "https://acme.example.test";
const KEY: &str = "reviewed-emergency-2026";
const REVOKE_KEY: &str = "revoke-session-key-2026";
const REASON: &str = "Reviewed break-glass outage response";

fn log_new() -> Log {
    Arc::new(Mutex::new(Vec::new()))
}

fn family() -> String {
    "0123456789abcdef".repeat(4)
}

fn account_key() -> String {
    "a".repeat(64)
}

fn revision() -> String {
    "b".repeat(64)
}

fn set(map: &mut HeaderMap, name: &'static str, value: &str) {
    map.insert(
        HeaderName::from_static(name),
        HeaderValue::from_str(value).unwrap(),
    );
}

fn with_cookie(value: &str) -> HeaderMap {
    let mut map = HeaderMap::new();
    set(&mut map, "cookie", value);
    map
}

fn account_cookie() -> String {
    format!("__Secure-erpx-account.session_token={}", family())
}

fn product_cookie() -> String {
    format!("__Host-erpx-product={family}", family = family())
}

fn json_headers(cookie: &str, origin: Option<&str>) -> HeaderMap {
    let mut map = with_cookie(cookie);
    set(&mut map, "content-type", "application/json");
    if let Some(origin) = origin {
        set(&mut map, "origin", origin);
    }
    map
}

struct FakeMfa {
    log: Log,
    secret: String,
    uri: String,
    enroll_error: Option<BusinessError>,
    verified_until: i64,
    verify_error: Option<BusinessError>,
}

fn mfa_fake() -> FakeMfa {
    FakeMfa {
        log: log_new(),
        secret: "JBSWY3DPEHPK3PXP".into(),
        uri: "otpauth://totp/ERPX:user-1?secret=JBSWY3DPEHPK3PXP&issuer=ERPX".into(),
        enroll_error: None,
        verified_until: fixture::NOW + 300_000,
        verify_error: None,
    }
}

impl AccountMfaRepository for FakeMfa {
    fn enroll<'a>(
        &'a self,
        proof: DeviceProof,
        audience: RequestAudience,
    ) -> AccountFuture<'a, MfaEnrollment> {
        self.log.lock().unwrap().push(format!(
            "enroll|{audience:?}|active={}",
            proof.active.is_some()
        ));
        let error = self.enroll_error.clone();
        let secret = self.secret.clone();
        let uri = self.uri.clone();
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(MfaEnrollment { secret, uri }),
            }
        })
    }
    fn verify<'a>(
        &'a self,
        proof: DeviceProof,
        audience: RequestAudience,
        code: String,
    ) -> AccountFuture<'a, MfaVerified> {
        self.log.lock().unwrap().push(format!(
            "verify|{audience:?}|{code}|active={}",
            proof.active.is_some()
        ));
        let error = self.verify_error.clone();
        let verified_until = self.verified_until;
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(MfaVerified { verified_until }),
            }
        })
    }
}

struct SeedParts {
    account_key: String,
    revision: String,
    mfa_enabled: bool,
    families: Vec<String>,
}

struct RecordedRevocation {
    input: RevokeSecurity,
    key: String,
    active: bool,
}

struct FakeSecurity {
    log: Log,
    seed: SeedParts,
    seed_error: Option<BusinessError>,
    revoked: RevokedSecurity,
    revoke_error: Option<BusinessError>,
    revocations: Arc<Mutex<Vec<RecordedRevocation>>>,
}

fn security_fake(log: Log) -> FakeSecurity {
    FakeSecurity {
        log,
        seed: SeedParts {
            account_key: account_key(),
            revision: revision(),
            mfa_enabled: true,
            families: vec![family()],
        },
        seed_error: None,
        revoked: RevokedSecurity {
            revoked: true,
            count: 1,
            reauthenticate: false,
        },
        revoke_error: None,
        revocations: Arc::new(Mutex::new(Vec::new())),
    }
}

impl AccountSecurityRepository for FakeSecurity {
    fn read<'a>(&'a self, _proof: DeviceProof) -> AccountFuture<'a, SecuritySeed> {
        self.log.lock().unwrap().push("read".into());
        let error = self.seed_error.clone();
        let seed = SecuritySeed {
            account_key: self.seed.account_key.clone(),
            revision: self.seed.revision.clone(),
            mfa_enabled: self.seed.mfa_enabled,
            mfa_fresh_until: None,
            families: self
                .seed
                .families
                .iter()
                .map(|handle| SecurityFamily {
                    handle: handle.clone(),
                    current: true,
                    created_at: 0,
                    expires_at: 0,
                    user_agent: None,
                    audiences: Vec::new(),
                })
                .collect(),
            legacy_sessions: 0,
        };
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(seed),
            }
        })
    }
    fn revoke<'a>(
        &'a self,
        proof: DeviceProof,
        input: RevokeSecurity,
        key: String,
    ) -> AccountFuture<'a, RevokedSecurity> {
        self.log.lock().unwrap().push("revoke".into());
        self.revocations.lock().unwrap().push(RecordedRevocation {
            input,
            key,
            active: proof.active.is_some(),
        });
        let error = self.revoke_error.clone();
        let revoked = self.revoked.clone();
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(revoked),
            }
        })
    }
}

struct FakeSessions {
    log: Log,
    facts: Option<(String, String)>,
    facts_error: Option<BusinessError>,
    rows: Vec<SessionRow>,
    listed: Arc<Mutex<Vec<String>>>,
}

fn sessions_fake(log: Log) -> FakeSessions {
    FakeSessions {
        log,
        facts: Some(("user-1".into(), "session-current".into())),
        facts_error: None,
        rows: vec![
            SessionRow {
                id: "session-current".into(),
                created_at: "2026-11-13T10:00:00.000Z".into(),
                expires_at: "2026-11-14T10:00:00.000Z".into(),
                user_agent: Some("Probe Browser".into()),
            },
            SessionRow {
                id: "session-other".into(),
                created_at: "2026-11-12T09:00:00.000Z".into(),
                expires_at: "2026-11-13T09:00:00.000Z".into(),
                user_agent: None,
            },
        ],
        listed: Arc::new(Mutex::new(Vec::new())),
    }
}

impl IamSessionPort for FakeSessions {
    fn facts<'a>(&'a self, _headers: &'a HeaderMap) -> AccountEntryFuture<'a, (String, String)> {
        self.log.lock().unwrap().push("facts".into());
        let error = self.facts_error.clone();
        let facts = self.facts.clone();
        Box::pin(async move {
            match error {
                Some(error) => Err(error),
                None => Ok(facts.unwrap()),
            }
        })
    }
    fn list<'a>(&'a self, user_id: &'a str) -> AccountEntryFuture<'a, Vec<SessionRow>> {
        self.log.lock().unwrap().push(format!("list:{user_id}"));
        self.listed.lock().unwrap().push(user_id.to_owned());
        let rows = self.rows.clone();
        Box::pin(async move { Ok(rows) })
    }
}

struct RecordedCall {
    kind: String,
    company: String,
    target_company: String,
    target_slug: Option<String>,
    input_company: String,
    input_slug: Option<String>,
    reason: String,
    key: String,
    now: i64,
    active: bool,
}

struct FakeCommands {
    calls: Arc<Mutex<Vec<RecordedCall>>>,
    activate: Result<Value, BusinessError>,
    revoke: Result<Value, BusinessError>,
    active: Result<Vec<ActiveRow>, BusinessError>,
}

fn commands_fake() -> FakeCommands {
    FakeCommands {
        calls: Arc::new(Mutex::new(Vec::new())),
        activate: Ok(json!({"activated": true})),
        revoke: Ok(json!({"revoked": true})),
        active: Ok(Vec::new()),
    }
}

impl FakeCommands {
    fn record(
        &self,
        kind: &str,
        proof: &DeviceProof,
        company: String,
        target_company: String,
        target_slug: Option<String>,
        input_company: String,
        input_slug: Option<String>,
        reason: String,
        key: String,
        now: i64,
    ) {
        self.calls.lock().unwrap().push(RecordedCall {
            kind: kind.into(),
            company,
            target_company,
            target_slug,
            input_company,
            input_slug,
            reason,
            key,
            now,
            active: proof.active.is_some(),
        });
    }
}

impl RecoveryCommands for FakeCommands {
    fn activate<'a>(
        &'a self,
        proof: DeviceProof,
        target: &'a RecoveryTarget,
        input: &'a RecoveryInput,
        key: &'a str,
        now: i64,
    ) -> AccountFuture<'a, Value> {
        self.record(
            "activate",
            &proof,
            String::new(),
            target.company_id.clone(),
            target.holding_slug.clone(),
            input.company_id.clone(),
            input.holding_slug.clone(),
            input.reason.clone(),
            key.to_owned(),
            now,
        );
        let result = self.activate.clone();
        Box::pin(async move { result })
    }
    fn revoke<'a>(
        &'a self,
        proof: DeviceProof,
        target: &'a RecoveryTarget,
        input: &'a RecoveryInput,
        key: &'a str,
        now: i64,
    ) -> AccountFuture<'a, Value> {
        self.record(
            "revoke",
            &proof,
            String::new(),
            target.company_id.clone(),
            target.holding_slug.clone(),
            input.company_id.clone(),
            input.holding_slug.clone(),
            input.reason.clone(),
            key.to_owned(),
            now,
        );
        let result = self.revoke.clone();
        Box::pin(async move { result })
    }
    fn active<'a>(
        &'a self,
        proof: DeviceProof,
        company_id: &'a str,
        now: i64,
    ) -> AccountFuture<'a, Vec<ActiveRow>> {
        self.record(
            "active",
            &proof,
            company_id.to_owned(),
            String::new(),
            None,
            String::new(),
            None,
            String::new(),
            String::new(),
            now,
        );
        let result = self.active.clone();
        Box::pin(async move { result })
    }
}

struct FakeRegistry {
    platform: RecoveryTarget,
    holdings: Vec<RecoveryTarget>,
}

impl RecoveryRegistry for FakeRegistry {
    fn platform(&self) -> RecoveryTarget {
        self.platform.clone()
    }
    fn holding(&self, slug: &str) -> Option<RecoveryTarget> {
        self.holdings
            .iter()
            .find(|target| target.holding_slug.as_deref() == Some(slug))
            .cloned()
    }
    fn holdings(&self) -> Vec<RecoveryTarget> {
        self.holdings.clone()
    }
}

fn test_backend(
    mfa: Arc<FakeMfa>,
    security: Arc<FakeSecurity>,
    sessions: Arc<FakeSessions>,
    platform: Arc<FakeCommands>,
    holding: Arc<FakeCommands>,
) -> PgAccountIamBackend {
    let registry = FakeRegistry {
        platform: RecoveryTarget {
            company_id: "platform".into(),
            holding_slug: None,
            display_name: "Platform".into(),
            commands: platform,
        },
        holdings: vec![RecoveryTarget {
            company_id: "holding-company".into(),
            holding_slug: Some("acme".into()),
            display_name: "Acme".into(),
            commands: holding,
        }],
    };
    let security = AccountSecurity::new(
        fixture::policy(),
        mfa,
        security,
        Arc::new(SystemAuthenticationSecrets),
    )
    .unwrap();
    let emergency = EmergencyAccess::new(
        fixture::policy(),
        Arc::new(SystemAuthenticationSecrets),
        Arc::new(registry),
        Arc::new(fixture::FixedClock),
    );
    PgAccountIamBackend::with_sessions(Arc::new(security), Arc::new(emergency), sessions)
}

fn idle_backend(
    mfa: Arc<FakeMfa>,
    security: Arc<FakeSecurity>,
    sessions: Arc<FakeSessions>,
) -> PgAccountIamBackend {
    test_backend(
        mfa,
        security,
        sessions,
        Arc::new(commands_fake()),
        Arc::new(commands_fake()),
    )
}

async fn run(
    backend: &PgAccountIamBackend,
    host: &str,
    headers: &HeaderMap,
    command: AccountIamCommand,
) -> Result<Value, BusinessError> {
    backend
        .execute(AccountIamRequest {
            host,
            headers,
            command,
        })
        .await
}

fn forward(path: &str, body: &[u8]) -> AccountIamCommand {
    AccountIamCommand::MfaForward {
        path: path.into(),
        body: body.to_vec(),
    }
}

#[tokio::test]
async fn mfa_enroll_returns_native_envelope_and_binds_account_audience() {
    let mfa = Arc::new(mfa_fake());
    let log = mfa.log.clone();
    let backend = idle_backend(
        mfa,
        Arc::new(security_fake(log_new())),
        Arc::new(sessions_fake(log_new())),
    );
    let headers = json_headers(&account_cookie(), Some(ACCOUNT_ORIGIN));
    let value = run(
        &backend,
        ACCOUNT_HOST,
        &headers,
        forward("mfa/enroll", b"{}"),
    )
    .await
    .unwrap();
    assert_eq!(
        value,
        json!({"data": {"secret": "JBSWY3DPEHPK3PXP", "uri": "otpauth://totp/ERPX:user-1?secret=JBSWY3DPEHPK3PXP&issuer=ERPX"}})
    );
    assert_eq!(
        log.lock().unwrap().as_slice(),
        ["enroll|Account|active=true"]
    );
}

#[tokio::test]
async fn mfa_verify_returns_revision_number_and_binds_code_and_audience() {
    let mfa = Arc::new(mfa_fake());
    let log = mfa.log.clone();
    let backend = idle_backend(
        mfa,
        Arc::new(security_fake(log_new())),
        Arc::new(sessions_fake(log_new())),
    );
    let mut headers = json_headers(&account_cookie(), Some(ACCOUNT_ORIGIN));
    set(
        &mut headers,
        "content-type",
        "application/json; charset=utf-8",
    );
    let value = run(
        &backend,
        ACCOUNT_HOST,
        &headers,
        forward("mfa/verify", br#"{"code":"123456"}"#),
    )
    .await
    .unwrap();
    assert_eq!(
        value,
        json!({"data": {"verifiedUntil": fixture::NOW + 300_000}})
    );
    assert_eq!(
        log.lock().unwrap().as_slice(),
        ["verify|Account|123456|active=true"]
    );
}

#[tokio::test]
async fn mfa_enroll_on_holding_host_uses_product_cookie_and_holding_audience() {
    let mfa = Arc::new(mfa_fake());
    let log = mfa.log.clone();
    let backend = idle_backend(
        mfa,
        Arc::new(security_fake(log_new())),
        Arc::new(sessions_fake(log_new())),
    );
    let headers = json_headers(&product_cookie(), Some(HOLDING_ORIGIN));
    run(
        &backend,
        HOLDING_HOST,
        &headers,
        forward("mfa/enroll", b"{}"),
    )
    .await
    .unwrap();
    let account_named = json_headers(&account_cookie(), Some(HOLDING_ORIGIN));
    run(
        &backend,
        HOLDING_HOST,
        &account_named,
        forward("mfa/enroll", b"{}"),
    )
    .await
    .unwrap();
    let seen = log.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(seen[0].starts_with("enroll|Holding {"), "{}", seen[0]);
    assert!(seen[0].ends_with("|active=true"), "{}", seen[0]);
    assert!(seen[1].starts_with("enroll|Holding {"), "{}", seen[1]);
    assert!(seen[1].ends_with("|active=false"), "{}", seen[1]);
}

#[tokio::test]
async fn mfa_forward_unknown_path_is_not_found_without_delegation() {
    let mfa = Arc::new(mfa_fake());
    let log = mfa.log.clone();
    let backend = idle_backend(
        mfa,
        Arc::new(security_fake(log_new())),
        Arc::new(sessions_fake(log_new())),
    );
    let headers = json_headers(&account_cookie(), Some(ACCOUNT_ORIGIN));
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            forward("mfa/other", b"{}"),
        )
        .await,
        "NOT_FOUND",
    );
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn mfa_forward_guards_reject_before_any_repository_work() {
    let mfa = Arc::new(mfa_fake());
    let log = mfa.log.clone();
    let backend = idle_backend(
        mfa,
        Arc::new(security_fake(log_new())),
        Arc::new(sessions_fake(log_new())),
    );
    let foreign = json_headers(&account_cookie(), Some("https://evil.test"));
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &foreign,
            forward("mfa/enroll", b"{}"),
        )
        .await,
        "ORIGIN_FORBIDDEN",
    );
    let valid = json_headers(&account_cookie(), Some(ACCOUNT_ORIGIN));
    fixture::assert_error(
        run(
            &backend,
            "unknown.example.test",
            &valid,
            forward("mfa/enroll", b"{}"),
        )
        .await,
        "NOT_FOUND",
    );
    let mut plain = json_headers(&account_cookie(), Some(ACCOUNT_ORIGIN));
    set(&mut plain, "content-type", "text/plain");
    fixture::assert_error(
        run(&backend, ACCOUNT_HOST, &plain, forward("mfa/enroll", b"{}")).await,
        "JSON_CONTENT_TYPE_REQUIRED",
    );
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &valid,
            forward("mfa/enroll", &vec![b'a'; 8193]),
        )
        .await,
        "REQUEST_BODY_TOO_LARGE",
    );
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &valid,
            forward("mfa/verify", br#"{"code":"123456","extra":1}"#),
        )
        .await,
        "INVALID_REQUEST_BODY",
    );
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &valid,
            forward("mfa/enroll", br#"{"unexpected":true}"#),
        )
        .await,
        "INVALID_REQUEST_BODY",
    );
    let mut doubled = json_headers(&account_cookie(), Some(ACCOUNT_ORIGIN));
    doubled.append(
        HeaderName::from_static("content-type"),
        HeaderValue::from_str("application/json").unwrap(),
    );
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &doubled,
            forward("mfa/enroll", b"{}"),
        )
        .await,
        "AMBIGUOUS_REQUEST_AUTHORITY",
    );
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn mfa_repository_errors_propagate_and_out_of_range_verify_fails_closed() {
    let mut denied = mfa_fake();
    denied.enroll_error = Some(BusinessError::new(
        FailureKind::Forbidden,
        "MFA_ENROLL_DENIED",
        "Enrollment is denied.",
    ));
    let backend = idle_backend(
        Arc::new(denied),
        Arc::new(security_fake(log_new())),
        Arc::new(sessions_fake(log_new())),
    );
    let headers = json_headers(&account_cookie(), Some(ACCOUNT_ORIGIN));
    let error = run(
        &backend,
        ACCOUNT_HOST,
        &headers,
        forward("mfa/enroll", b"{}"),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "MFA_ENROLL_DENIED");
    assert_eq!(error.kind, FailureKind::Forbidden);
    for verified_until in [-1, i64::MAX] {
        let mut fake = mfa_fake();
        fake.verified_until = verified_until;
        let backend = idle_backend(
            Arc::new(fake),
            Arc::new(security_fake(log_new())),
            Arc::new(sessions_fake(log_new())),
        );
        fixture::assert_error(
            run(
                &backend,
                ACCOUNT_HOST,
                &headers,
                forward("mfa/verify", br#"{"code":"123456"}"#),
            )
            .await,
            "INVALID_DEVICE_REVISION",
        );
    }
}

#[tokio::test]
async fn emergency_active_aggregates_platform_and_holding_scopes() {
    let mut platform = commands_fake();
    platform.active = Ok(vec![ActiveRow {
        company_id: "platform".into(),
        reason: "Platform outage response".into(),
        expires_at: fixture::NOW + 3_600_000,
    }]);
    let mut holding = commands_fake();
    holding.active = Ok(vec![ActiveRow {
        company_id: "c-1".into(),
        reason: "Holding outage response".into(),
        expires_at: fixture::NOW + 1_800_000,
    }]);
    let platform = Arc::new(platform);
    let holding = Arc::new(holding);
    let platform_calls = platform.calls.clone();
    let holding_calls = holding.calls.clone();
    let backend = test_backend(
        Arc::new(mfa_fake()),
        Arc::new(security_fake(log_new())),
        Arc::new(sessions_fake(log_new())),
        platform,
        holding,
    );
    let headers = with_cookie(&account_cookie());
    let value = run(
        &backend,
        ACCOUNT_HOST,
        &headers,
        AccountIamCommand::EmergencyActive,
    )
    .await
    .unwrap();
    assert_eq!(value["access"][0]["companyId"], json!("platform"));
    assert_eq!(value["access"][0]["holdingSlug"], Value::Null);
    assert_eq!(
        value["access"][0]["scopeLabel"],
        json!("Platform administration")
    );
    assert_eq!(
        value["access"][0]["reason"],
        json!("Platform outage response")
    );
    assert_eq!(value["access"][1]["companyId"], json!("c-1"));
    assert_eq!(value["access"][1]["holdingSlug"], json!("acme"));
    assert_eq!(value["access"][1]["scopeLabel"], json!("Acme · c-1"));
    assert_eq!(
        value["access"][1]["expiresAt"],
        json!(fixture::NOW + 1_800_000)
    );
    assert_eq!(value["unavailableScopes"], json!([]));
    let platform_seen = platform_calls.lock().unwrap();
    assert_eq!(platform_seen.len(), 1);
    assert_eq!(platform_seen[0].kind, "active");
    assert_eq!(platform_seen[0].company, "platform");
    assert_eq!(platform_seen[0].now, fixture::NOW);
    assert!(platform_seen[0].active);
    let holding_seen = holding_calls.lock().unwrap();
    assert_eq!(holding_seen.len(), 1);
    assert_eq!(holding_seen[0].kind, "active");
    assert_eq!(holding_seen[0].company, "");
    drop(platform_seen);
    drop(holding_seen);
    fixture::assert_error(
        run(
            &backend,
            HOLDING_HOST,
            &headers,
            AccountIamCommand::EmergencyActive,
        )
        .await,
        "NOT_FOUND",
    );
    assert_eq!(platform_calls.lock().unwrap().len(), 1);
    assert_eq!(holding_calls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn emergency_active_reports_failed_holding_scope_without_hiding_platform_rows() {
    let mut platform = commands_fake();
    platform.active = Ok(vec![ActiveRow {
        company_id: "platform".into(),
        reason: "Platform outage response".into(),
        expires_at: fixture::NOW + 3_600_000,
    }]);
    let mut holding = commands_fake();
    holding.active = Err(BusinessError::new(
        FailureKind::Unavailable,
        "HOLDING_UNAVAILABLE",
        "Holding scope is unavailable.",
    ));
    let backend = test_backend(
        Arc::new(mfa_fake()),
        Arc::new(security_fake(log_new())),
        Arc::new(sessions_fake(log_new())),
        Arc::new(platform),
        Arc::new(holding),
    );
    let headers = with_cookie(&account_cookie());
    let value = run(
        &backend,
        ACCOUNT_HOST,
        &headers,
        AccountIamCommand::EmergencyActive,
    )
    .await
    .unwrap();
    assert_eq!(value["access"].as_array().unwrap().len(), 1);
    assert_eq!(value["access"][0]["companyId"], json!("platform"));
    assert_eq!(
        value["unavailableScopes"],
        json!(["Acme · holding-company"])
    );
    let mut platform_down = commands_fake();
    platform_down.active = Err(BusinessError::new(
        FailureKind::Unavailable,
        "PLATFORM_UNAVAILABLE",
        "Platform scope is unavailable.",
    ));
    let backend = test_backend(
        Arc::new(mfa_fake()),
        Arc::new(security_fake(log_new())),
        Arc::new(sessions_fake(log_new())),
        Arc::new(platform_down),
        Arc::new(commands_fake()),
    );
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            AccountIamCommand::EmergencyActive,
        )
        .await,
        "PLATFORM_UNAVAILABLE",
    );
}

fn emergency_backend() -> (PgAccountIamBackend, Arc<FakeCommands>, Arc<FakeCommands>) {
    let platform = Arc::new(commands_fake());
    let holding = Arc::new(commands_fake());
    let platform_calls = platform.clone();
    let holding_calls = holding.clone();
    let backend = test_backend(
        Arc::new(mfa_fake()),
        Arc::new(security_fake(log_new())),
        Arc::new(sessions_fake(log_new())),
        platform,
        holding,
    );
    (backend, platform_calls, holding_calls)
}

#[tokio::test]
async fn emergency_activate_delegates_platform_scope_with_server_clock_and_key() {
    let (backend, platform, holding) = emergency_backend();
    let headers = with_cookie(&account_cookie());
    let value = run(
        &backend,
        ACCOUNT_HOST,
        &headers,
        AccountIamCommand::EmergencyActivate {
            input: json!({"companyId": "platform", "reason": REASON}),
            idempotency_key: KEY.into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(value, json!({"activated": true}));
    assert!(holding.calls.lock().unwrap().is_empty());
    let calls = platform.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].kind, "activate");
    assert_eq!(calls[0].target_company, "platform");
    assert_eq!(calls[0].target_slug, None);
    assert_eq!(calls[0].input_company, "platform");
    assert_eq!(calls[0].input_slug, None);
    assert_eq!(calls[0].reason, REASON);
    assert_eq!(calls[0].key, KEY);
    assert_eq!(calls[0].now, fixture::NOW);
    assert!(calls[0].active);
}

#[tokio::test]
async fn emergency_activate_and_revoke_delegate_holding_scope_from_input() {
    let (backend, platform, holding) = emergency_backend();
    let headers = with_cookie(&account_cookie());
    let input = json!({"companyId": "c-1", "holdingSlug": "acme", "reason": REASON});
    let value = run(
        &backend,
        ACCOUNT_HOST,
        &headers,
        AccountIamCommand::EmergencyActivate {
            input: input.clone(),
            idempotency_key: KEY.into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(value, json!({"activated": true}));
    let value = run(
        &backend,
        ACCOUNT_HOST,
        &headers,
        AccountIamCommand::EmergencyRevoke {
            input,
            idempotency_key: KEY.into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(value, json!({"revoked": true}));
    assert!(platform.calls.lock().unwrap().is_empty());
    let calls = holding.calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].kind, "activate");
    assert_eq!(calls[1].kind, "revoke");
    for call in calls.iter() {
        assert_eq!(call.target_company, "c-1");
        assert_eq!(call.target_slug.as_deref(), Some("acme"));
        assert_eq!(call.input_company, "c-1");
        assert_eq!(call.input_slug.as_deref(), Some("acme"));
        assert_eq!(call.reason, REASON);
        assert_eq!(call.key, KEY);
        assert_eq!(call.now, fixture::NOW);
        assert!(call.active);
    }
}

#[tokio::test]
async fn emergency_commands_fail_closed_before_delegation() {
    let (backend, platform, holding) = emergency_backend();
    let headers = with_cookie(&account_cookie());
    let activate = |input: Value, key: &str| AccountIamCommand::EmergencyActivate {
        input,
        idempotency_key: key.into(),
    };
    fixture::assert_error(
        run(
            &backend,
            HOLDING_HOST,
            &headers,
            activate(json!({"companyId": "platform", "reason": REASON}), KEY),
        )
        .await,
        "NOT_FOUND",
    );
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            activate(json!({"companyId": "platform", "reason": REASON}), "short"),
        )
        .await,
        "COMMAND_KEY_REQUIRED",
    );
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            activate(
                json!({"companyId": "platform", "reason": REASON, "extra": true}),
                KEY,
            ),
        )
        .await,
        "VALIDATION_FAILED",
    );
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            activate(json!({"companyId": "c-1", "reason": REASON}), KEY),
        )
        .await,
        "WORKSPACE_REQUIRED",
    );
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            activate(
                json!({"companyId": "c-1", "holdingSlug": "missing", "reason": REASON}),
                KEY,
            ),
        )
        .await,
        "WORKSPACE_REQUIRED",
    );
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            AccountIamCommand::EmergencyRevoke {
                input: json!({"companyId": "platform", "reason": "short"}),
                idempotency_key: KEY.into(),
            },
        )
        .await,
        "VALIDATION_FAILED",
    );
    assert!(platform.calls.lock().unwrap().is_empty());
    assert!(holding.calls.lock().unwrap().is_empty());
}

fn seed_backend(
    configure_security: impl FnOnce(&mut FakeSecurity),
    configure_sessions: impl FnOnce(&mut FakeSessions),
) -> (PgAccountIamBackend, Log, Arc<Mutex<Vec<String>>>) {
    let log = log_new();
    let mut security = security_fake(log.clone());
    configure_security(&mut security);
    let mut sessions = sessions_fake(log.clone());
    configure_sessions(&mut sessions);
    let listed = sessions.listed.clone();
    let backend = idle_backend(Arc::new(mfa_fake()), Arc::new(security), Arc::new(sessions));
    (backend, log, listed)
}

#[tokio::test]
async fn security_seed_combines_facts_security_read_and_session_list() {
    let (backend, log, listed) = seed_backend(|_| {}, |_| {});
    let headers = with_cookie(&account_cookie());
    let value = run(
        &backend,
        ACCOUNT_HOST,
        &headers,
        AccountIamCommand::SecuritySeed,
    )
    .await
    .unwrap();
    assert_eq!(
        value,
        json!({
            "mfaEnabled": true,
            "sessions": [
                {
                    "id": "session-current",
                    "createdAt": "2026-11-13T10:00:00.000Z",
                    "expiresAt": "2026-11-14T10:00:00.000Z",
                    "userAgent": "Probe Browser"
                },
                {
                    "id": "session-other",
                    "createdAt": "2026-11-12T09:00:00.000Z",
                    "expiresAt": "2026-11-13T09:00:00.000Z",
                    "userAgent": null
                }
            ],
            "currentSessionId": "session-current"
        })
    );
    assert_eq!(
        log.lock().unwrap().as_slice(),
        ["facts", "read", "list:user-1"]
    );
    assert_eq!(listed.lock().unwrap().as_slice(), ["user-1"]);
    let (backend, _, _) = seed_backend(|security| security.seed.mfa_enabled = false, |_| {});
    let value = run(
        &backend,
        ACCOUNT_HOST,
        &headers,
        AccountIamCommand::SecuritySeed,
    )
    .await
    .unwrap();
    assert_eq!(value["mfaEnabled"], json!(false));
    assert_eq!(value["currentSessionId"], json!("session-current"));
}

#[tokio::test]
async fn security_seed_refuses_non_account_host_and_propagates_failures() {
    let (backend, log, _) = seed_backend(|_| {}, |_| {});
    let headers = with_cookie(&account_cookie());
    fixture::assert_error(
        run(
            &backend,
            HOLDING_HOST,
            &headers,
            AccountIamCommand::SecuritySeed,
        )
        .await,
        "NOT_FOUND",
    );
    assert!(log.lock().unwrap().is_empty());
    let (backend, log, _) = seed_backend(
        |_| {},
        |sessions| {
            sessions.facts_error = Some(BusinessError::new(
                FailureKind::Unauthenticated,
                "UNAUTHENTICATED",
                "Sign in to continue.",
            ));
        },
    );
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            AccountIamCommand::SecuritySeed,
        )
        .await,
        "UNAUTHENTICATED",
    );
    assert_eq!(log.lock().unwrap().as_slice(), ["facts"]);
    let (backend, log, listed) = seed_backend(
        |security| {
            security.seed_error = Some(BusinessError::new(
                FailureKind::Unavailable,
                "SECURITY_READ_FAILED",
                "Security read failed.",
            ));
        },
        |_| {},
    );
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            AccountIamCommand::SecuritySeed,
        )
        .await,
        "SECURITY_READ_FAILED",
    );
    assert_eq!(log.lock().unwrap().as_slice(), ["facts", "read"]);
    assert!(listed.lock().unwrap().is_empty());
}

fn revoke_headers(origin: Option<&str>, key: Option<&str>) -> HeaderMap {
    let mut map = with_cookie(&account_cookie());
    if let Some(origin) = origin {
        set(&mut map, "origin", origin);
    }
    if let Some(key) = key {
        set(&mut map, "idempotency-key", key);
    }
    map
}

fn revoke_backend(
    configure: impl FnOnce(&mut FakeSecurity),
) -> (
    PgAccountIamBackend,
    Log,
    Arc<Mutex<Vec<RecordedRevocation>>>,
) {
    let log = log_new();
    let mut security = security_fake(log.clone());
    configure(&mut security);
    let revocations = security.revocations.clone();
    let backend = idle_backend(
        Arc::new(mfa_fake()),
        Arc::new(security),
        Arc::new(sessions_fake(log_new())),
    );
    (backend, log, revocations)
}

#[tokio::test]
async fn sessions_revoke_delegates_family_revoke_with_captured_seed_and_key() {
    let (backend, log, revocations) = revoke_backend(|_| {});
    let headers = revoke_headers(Some(ACCOUNT_ORIGIN), Some(REVOKE_KEY));
    let value = run(
        &backend,
        ACCOUNT_HOST,
        &headers,
        AccountIamCommand::SessionsRevoke { id: family() },
    )
    .await
    .unwrap();
    assert_eq!(value, json!({"revoked": true}));
    assert_eq!(log.lock().unwrap().as_slice(), ["read", "revoke"]);
    let seen = revocations.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].input.account_key, account_key());
    assert_eq!(seen[0].input.expected_revision, revision());
    assert_eq!(seen[0].input.scope, "family");
    assert_eq!(seen[0].input.family.as_deref(), Some(family().as_str()));
    assert_eq!(seen[0].input.reason, "Revoke session from account IAM");
    assert_eq!(seen[0].key, REVOKE_KEY);
    assert!(seen[0].active);
}

#[tokio::test]
async fn sessions_revoke_fails_closed_without_origin_family_or_valid_key() {
    let (backend, log, revocations) = revoke_backend(|_| {});
    let missing_origin = revoke_headers(None, Some(REVOKE_KEY));
    let error = run(
        &backend,
        ACCOUNT_HOST,
        &missing_origin,
        AccountIamCommand::SessionsRevoke { id: family() },
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "ORIGIN_FORBIDDEN");
    assert_eq!(error.message, "Use ERPX Account to manage your sign-ins.");
    assert!(log.lock().unwrap().is_empty());
    let headers = revoke_headers(Some(ACCOUNT_ORIGIN), Some(REVOKE_KEY));
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            AccountIamCommand::SessionsRevoke {
                id: "fedcba9876543210".repeat(4),
            },
        )
        .await,
        "ACCOUNT_SESSION_FAMILY_REQUIRED",
    );
    assert_eq!(log.lock().unwrap().as_slice(), ["read"]);
    assert!(revocations.lock().unwrap().is_empty());
    let keyless = revoke_headers(Some(ACCOUNT_ORIGIN), None);
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &keyless,
            AccountIamCommand::SessionsRevoke { id: family() },
        )
        .await,
        "IDEMPOTENCY_KEY_REQUIRED",
    );
    assert!(revocations.lock().unwrap().is_empty());
    fixture::assert_error(
        run(
            &backend,
            HOLDING_HOST,
            &headers,
            AccountIamCommand::SessionsRevoke { id: family() },
        )
        .await,
        "NOT_FOUND",
    );
    assert!(revocations.lock().unwrap().is_empty());
}

#[tokio::test]
async fn sessions_revoke_rejects_malformed_seed_false_receipts_and_repo_errors() {
    let (backend, log, revocations) = revoke_backend(|security| {
        security.seed.revision = "not-a-revision".into();
    });
    let headers = revoke_headers(Some(ACCOUNT_ORIGIN), Some(REVOKE_KEY));
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            AccountIamCommand::SessionsRevoke { id: family() },
        )
        .await,
        "INVALID_ACCOUNT_SECURITY",
    );
    assert_eq!(log.lock().unwrap().as_slice(), ["read"]);
    assert!(revocations.lock().unwrap().is_empty());
    let (backend, _, revocations) = revoke_backend(|security| {
        security.revoked = RevokedSecurity {
            revoked: false,
            count: 0,
            reauthenticate: false,
        };
    });
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            AccountIamCommand::SessionsRevoke { id: family() },
        )
        .await,
        "NATIVE_ACCOUNT_SECURITY_RESPONSE_INVALID",
    );
    assert_eq!(revocations.lock().unwrap().len(), 1);
    let (backend, _, _) = revoke_backend(|security| {
        security.revoke_error = Some(BusinessError::new(
            FailureKind::Conflict,
            "REVOKE_FAILED",
            "Revoke failed.",
        ));
    });
    fixture::assert_error(
        run(
            &backend,
            ACCOUNT_HOST,
            &headers,
            AccountIamCommand::SessionsRevoke { id: family() },
        )
        .await,
        "REVOKE_FAILED",
    );
}
