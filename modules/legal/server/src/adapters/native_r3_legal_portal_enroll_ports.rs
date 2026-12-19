//! Composition ports for Legal portal enrollment (deletion-packet E2/E4/E5).
//!
//! Wave-1 (`native_r3_legal_portal`) landed the enroll router behind
//! `Unavailable*` stubs and wave-3 (`native_r3_legal_portal_enroll`) landed
//! the Postgres access/attempt owners behind two composition ports
//! (`PortalEnrollTokenVerify`, `PortalEnrollHoldingResolve`). This sibling
//! module supplies the missing owner-local adapters composition can pin
//! without editing those files:
//!
//! - `Hs256PortalEnrollTokenVerify` + `verify_enroll_token`: the retired
//!   `enrollmentAccess` JWT check (HS256, audience
//!   `erpx-legal-enrollment`, expiry, `{slug, shareId}` claims) exactly as
//!   the mounted account ingress verifies it
//!   (`verify_legal_enrollment_token` in composition).
//! - `StaticPortalEnrollHoldingResolve`: slug -> Holding id from the
//!   registered holdings table, mirroring the ingress lookup (id or slug).
//! - `PoolLegalEnrollAccount`: the `PortalEnrollAccount` port. It replays
//!   the mounted `POST /api/v1/account/legal-enrollment` ingress contract
//!   in-process: verify token, closed continuation check, share-email read
//!   on the resolved Holding pool, then
//!   `AccountCredentials::sign_up_legal`. Native replies map to
//!   `Created` / `Rejected{status, body}` passthrough / `InvalidReply`,
//!   mirroring the retired route's `nativeAccountHttp` handling.
//! - `PortalEnrollEmailAdapter`: the `PortalEnrollEmail` port over a
//!   transport trait, plus `email_port`, mirroring the customer-portal
//!   invitation worker selection (sandbox adapter when requested, else
//!   live Resend pair, else fail-closed unconfigured). The sensitive-body
//!   encryption/receipt transport itself stays composition-supplied (the
//!   customer-authority Resend/sandbox precedent types); this module owns
//!   the field mapping, the delivery-key pass-through and selection.
//!
//! No transport, gateway or composition wiring lives here: composition
//! builds the verifier secret, the holdings table, the credentials owner
//! and the email transports, then pins these adapters behind
//! `enroll_router` next to `PgPortalEnrollAccess` / `PgPortalEnrollAttempt`.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use erpx_identity_access_server::public::AccountCredentials;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::Row;

use super::native_r3_legal_portal::{
    ENROLLMENT_AUDIENCE, PortalEnrollAccount, PortalEnrollAccountInput, PortalEnrollAccountOutcome,
    PortalEnrollEmail, PortalEnrollEmailInput, PortalFuture,
};
use super::native_r3_legal_portal_enroll::{
    PortalEnrollClaims, PortalEnrollHoldingResolve, PortalEnrollTokenVerify,
};

fn config_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("LEGAL_PORTAL_CONFIG_INVALID", message)
}

fn token_invalid() -> BusinessError {
    BusinessError::invalid(
        "LEGAL_ENROLLMENT_TOKEN_INVALID",
        "This Legal invitation is unavailable.",
    )
}

fn continuation_invalid() -> BusinessError {
    BusinessError::invalid(
        "LEGAL_ENROLLMENT_CONTINUATION_INVALID",
        "This Legal invitation return is unavailable.",
    )
}

fn enroll_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_ENROLLMENT_UNAVAILABLE",
        "The Legal invitation is unavailable.",
    )
}

fn share_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_INVITATION_UNAVAILABLE",
        "This Legal invitation is unavailable.",
    )
}

fn email_not_configured() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EMAIL_NOT_CONFIGURED",
        "Configure the invitation email provider before retrying.",
    )
}

/// HMAC-SHA256 over the platform `sha2` (the legal crate carries no `ring`
/// or `hmac` dependency); byte-identical to the mounted ingress helper.
fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut normalized = [0_u8; BLOCK];
    if key.len() > BLOCK {
        normalized[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        normalized[..key.len()].copy_from_slice(key);
    }
    let mut inner_pad = [0x36_u8; BLOCK];
    let mut outer_pad = [0x5c_u8; BLOCK];
    for index in 0..BLOCK {
        inner_pad[index] ^= normalized[index];
        outer_pad[index] ^= normalized[index];
    }
    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(data);
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner);
    outer.finalize().into()
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0_u8;
    for (l, r) in left.iter().zip(right) {
        difference |= l ^ r;
    }
    difference == 0
}

/// Unpadded base64url decode (the crate's `base64` dependency is optional
/// behind `trust-materials`, so the enrollment path cannot rely on it).
/// Rejects padding, whitespace and any non-alphabet byte.
fn b64url_decode(value: &str) -> Option<Vec<u8>> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut table = [0xff_u8; 256];
    for (index, byte) in ALPHABET.iter().enumerate() {
        table[*byte as usize] = index as u8;
    }
    let bytes = value.as_bytes();
    if bytes.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4 + 3);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for &byte in bytes {
        let value = table[byte as usize];
        if value == 0xff {
            return None;
        }
        acc = (acc << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Maximum enrollment-token length, mirroring the mounted ingress.
pub const ENROLL_TOKEN_MAX_LEN: usize = 8192;

/// Verify a Legal enrollment token exactly like the mounted account
/// ingress (`verify_legal_enrollment_token`): HS256 signature over
/// `header.payload`, audience `ENROLLMENT_AUDIENCE`, `exp` strictly after
/// `now_ms`, and bounded non-empty `slug` / `shareId` claims. Every
/// failure is the same `LEGAL_ENROLLMENT_TOKEN_INVALID` so no step of the
/// check leaks to the caller.
pub fn verify_enroll_token(
    secret: &[u8],
    token: &str,
    now_ms: i64,
) -> Result<PortalEnrollClaims, BusinessError> {
    if token.chars().count() > ENROLL_TOKEN_MAX_LEN {
        return Err(token_invalid());
    }
    let mut parts = token.split('.');
    let (raw_header, raw_payload, signature) = (
        parts.next().ok_or_else(token_invalid)?,
        parts.next().ok_or_else(token_invalid)?,
        parts.next().ok_or_else(token_invalid)?,
    );
    if parts.next().is_some() {
        return Err(token_invalid());
    }
    let decode = |value: &str| b64url_decode(value).ok_or_else(token_invalid);
    let header: serde_json::Value =
        serde_json::from_slice(&decode(raw_header)?).map_err(|_| token_invalid())?;
    if header.get("alg").and_then(serde_json::Value::as_str) != Some("HS256") {
        return Err(token_invalid());
    }
    let payload: serde_json::Value =
        serde_json::from_slice(&decode(raw_payload)?).map_err(|_| token_invalid())?;
    let expected = hmac_sha256(secret, format!("{raw_header}.{raw_payload}").as_bytes());
    if !constant_time_eq(&decode(signature)?, &expected) {
        return Err(token_invalid());
    }
    if payload.get("aud").and_then(serde_json::Value::as_str) != Some(ENROLLMENT_AUDIENCE) {
        return Err(token_invalid());
    }
    let expires = payload
        .get("exp")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(token_invalid)?;
    if expires <= now_ms / 1000 {
        return Err(token_invalid());
    }
    let slug = payload
        .get("slug")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty() && value.chars().count() <= 128)
        .ok_or_else(token_invalid)?
        .to_owned();
    let share_id = payload
        .get("shareId")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .ok_or_else(token_invalid)?
        .to_owned();
    Ok(PortalEnrollClaims { slug, share_id })
}

/// The `PortalEnrollTokenVerify` port over `verify_enroll_token`:
/// composition supplies the `BETTER_AUTH_SECRET` bytes and the clock.
/// An empty secret is a composition error, never a silent always-fail
/// verifier.
pub struct Hs256PortalEnrollTokenVerify {
    secret: Arc<Vec<u8>>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl Hs256PortalEnrollTokenVerify {
    pub fn new(
        secret: Vec<u8>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        if secret.is_empty() {
            return Err(config_invalid("Use a configured enrollment token secret."));
        }
        Ok(Self {
            secret: Arc::new(secret),
            clock,
        })
    }
}

impl PortalEnrollTokenVerify for Hs256PortalEnrollTokenVerify {
    fn verify<'a>(&'a self, token: &'a str) -> PortalFuture<'a, PortalEnrollClaims> {
        Box::pin(async move { verify_enroll_token(&self.secret, token, self.clock.now().get()) })
    }
}

/// Shared validation for `(holding_id, slug)` registration tables: the
/// mounted ingress table shape. Non-empty, distinct ids, distinct slugs.
fn check_holding_pairs(pairs: &[(String, String)]) -> Result<(), BusinessError> {
    let invalid = || config_invalid("Use exact distinct registered portal targets.");
    if pairs.is_empty() {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut slugs = BTreeSet::new();
    for (holding_id, slug) in pairs {
        if holding_id.is_empty()
            || slug.is_empty()
            || !ids.insert(holding_id.as_str())
            || !slugs.insert(slug.as_str())
        {
            return Err(invalid());
        }
    }
    Ok(())
}

/// Slug -> Holding id resolution from the registered holdings table,
/// mirroring the mounted ingress find (`holding_id == slug ||
/// holding_slug == slug`): a claim slug matches either the registered
/// slug or the Holding id itself. Composition builds this from the same
/// holdings registration it mounts the portal pools from.
pub struct StaticPortalEnrollHoldingResolve {
    by_slug: BTreeMap<String, String>,
    ids: BTreeSet<String>,
}

impl StaticPortalEnrollHoldingResolve {
    /// `entries` are `(holding_id, slug)` pairs.
    pub fn new(entries: Vec<(String, String)>) -> Result<Self, BusinessError> {
        check_holding_pairs(&entries)?;
        let mut by_slug = BTreeMap::new();
        let mut ids = BTreeSet::new();
        for (holding_id, slug) in entries {
            ids.insert(holding_id.clone());
            by_slug.insert(slug, holding_id);
        }
        Ok(Self { by_slug, ids })
    }

    /// Resolve a claim slug to its Holding id, or `None` when unregistered.
    pub fn resolve_key(&self, slug: &str) -> Option<String> {
        if let Some(holding_id) = self.by_slug.get(slug) {
            return Some(holding_id.clone());
        }
        self.ids.contains(slug).then(|| slug.to_owned())
    }
}

impl PortalEnrollHoldingResolve for StaticPortalEnrollHoldingResolve {
    fn holding_key<'a>(&'a self, slug: &'a str) -> PortalFuture<'a, String> {
        Box::pin(async move { self.resolve_key(slug).ok_or_else(token_invalid) })
    }
}

/// The retired route's email gate: both `RESEND_API_KEY` and
/// `RESEND_FROM` must be present and non-empty (TS truthiness on the env
/// pair). Composition passes this as `email_configured` to
/// `PgPortalEnrollAccess` and uses the same pair to select the live
/// email transport.
pub fn resend_pair_configured(api_key: Option<&str>, from: Option<&str>) -> bool {
    matches!((api_key, from), (Some(key), Some(from)) if !key.is_empty() && !from.is_empty())
}

/// Alias of `resend_pair_configured` named for the access-port gate.
pub fn enroll_email_configured(api_key: Option<&str>, from: Option<&str>) -> bool {
    resend_pair_configured(api_key, from)
}

/// The identity-access legal sign-up port behind the account adapter:
/// creates the native credential for the share email and returns the raw
/// verification proof token. Composition supplies the real
/// `AccountCredentials`; tests supply fakes.
pub trait LegalEnrollCredentials: Send + Sync {
    fn sign_up_legal<'a>(
        &'a self,
        name: &'a str,
        email: &'a str,
        password: &'a str,
        token: &'a str,
        continuation: &'a str,
    ) -> PortalFuture<'a, String>;
}

impl LegalEnrollCredentials for AccountCredentials {
    fn sign_up_legal<'a>(
        &'a self,
        name: &'a str,
        email: &'a str,
        password: &'a str,
        token: &'a str,
        continuation: &'a str,
    ) -> PortalFuture<'a, String> {
        let name = name.to_owned();
        let email = email.to_owned();
        let password = password.to_owned();
        let token = token.to_owned();
        let continuation = continuation.to_owned();
        Box::pin(async move {
            self.sign_up_legal(name, &email, password, token, Some(&continuation))
                .await
        })
    }
}

/// The share-email read inside the mounted legal-enrollment ingress,
/// verbatim (`$1` share id, `$2` now-ms): the retained share's email on
/// the resolved Holding pool. Unlike the access read
/// (`ENROLL_SHARE_SQL`) it carries no purchase slot and no
/// `user_id IS NULL` clause — it is the ingress contract, mirrored
/// byte-for-byte so the in-process adapter and the mounted endpoint
/// cannot drift.
pub const LEGAL_ENROLL_ACCOUNT_SHARE_SQL: &str = concat!(
    "SELECT s.email FROM legal_shares s ",
    "JOIN legal_items i ON i.id=s.item_id ",
    "JOIN legal_documents d ON d.id=s.document_id AND d.item_id=i.id ",
    "JOIN legal_settings st ON st.company_id=i.company_id AND st.enabled ",
    "WHERE s.id=$1 AND s.expires_at>$2 AND s.revoked_at IS NULL ",
    "AND NOT EXISTS(SELECT 1 FROM legal_destructions x WHERE x.item_id=i.id AND x.state IN ('executing','completed'))"
);

/// HTTP status for a native ingress error kind, exactly the mounted
/// `legal_enrollment` handler mapping.
pub fn legal_enroll_status(kind: FailureKind) -> u16 {
    match kind {
        FailureKind::InvalidInput => 422,
        FailureKind::Unauthenticated => 401,
        FailureKind::Forbidden => 403,
        FailureKind::NotFound => 404,
        FailureKind::Conflict => 409,
        FailureKind::Unavailable => 503,
    }
}

/// A native ingress error as the retired route's passthrough reply:
/// status by kind, body `{"error":{"code","message"}}`.
pub fn legal_enroll_rejected(error: &BusinessError) -> PortalEnrollAccountOutcome {
    PortalEnrollAccountOutcome::Rejected {
        status: legal_enroll_status(error.kind),
        body: serde_json::json!({"error": {"code": &error.code, "message": &error.message}})
            .to_string(),
    }
}

/// Create the account for an already-resolved share email and map the
/// reply like the ingress contract: a non-empty verification token is
/// `Created` with the continuation echoed as the callback (the mounted
/// handler returns `callbackURL = continuation` verbatim); an empty
/// token is the retired missing-fields reply (`InvalidReply`, which the
/// application turns into 503 `LEGAL_ENROLLMENT_UNAVAILABLE`); a
/// credentials error is the passthrough `Rejected`.
pub async fn legal_enroll_with_email<C>(
    credentials: &C,
    name: &str,
    password: &str,
    token: &str,
    continuation: &str,
    email: &str,
) -> PortalEnrollAccountOutcome
where
    C: LegalEnrollCredentials + ?Sized,
{
    match credentials
        .sign_up_legal(name, email, password, token, continuation)
        .await
    {
        Ok(verification_token) if !verification_token.is_empty() => {
            PortalEnrollAccountOutcome::Created {
                verification_token,
                callback_url: continuation.to_owned(),
            }
        }
        Ok(_) => PortalEnrollAccountOutcome::InvalidReply,
        Err(error) => legal_enroll_rejected(&error),
    }
}

/// `PortalEnrollAccount` over the mounted legal-enrollment ingress
/// contract, in-process: verify the token, enforce the closed
/// continuation (`/legal-portal/continue?…`, ≤ 4096), find the Holding
/// by id or slug, read the share email on that Holding's pool, then
/// `sign_up_legal`. Every native reply becomes `Created` /
/// `Rejected` passthrough, so the wave-1 application sees exactly the
/// outcomes the retired `nativeAccountHttp` call produced; `create`
/// itself never errors: every failure is a native-style `Rejected`.
pub struct PoolLegalEnrollAccount<C> {
    credentials: Arc<C>,
    secret: Arc<Vec<u8>>,
    clock: Arc<dyn Clock + Send + Sync>,
    holdings: Vec<(String, String, DatabasePool)>,
}

impl<C> PoolLegalEnrollAccount<C> {
    /// `holdings` are `(holding_id, slug, pool)` triples — the mounted
    /// ingress registration shape minus nothing.
    pub fn new(
        credentials: Arc<C>,
        secret: Vec<u8>,
        clock: Arc<dyn Clock + Send + Sync>,
        holdings: Vec<(String, String, DatabasePool)>,
    ) -> Result<Self, BusinessError> {
        if secret.is_empty() {
            return Err(config_invalid("Use a configured enrollment token secret."));
        }
        let pairs: Vec<(String, String)> = holdings
            .iter()
            .map(|(holding_id, slug, _)| (holding_id.clone(), slug.clone()))
            .collect();
        check_holding_pairs(&pairs)?;
        Ok(Self {
            credentials,
            secret: Arc::new(secret),
            clock,
            holdings,
        })
    }

    fn pool_for_slug(&self, slug: &str) -> Option<DatabasePool> {
        self.holdings
            .iter()
            .find(|(holding_id, holding_slug, _)| holding_id == slug || holding_slug == slug)
            .map(|(_, _, pool)| pool.clone())
    }
}

impl<C> PortalEnrollAccount for PoolLegalEnrollAccount<C>
where
    C: LegalEnrollCredentials,
{
    fn create<'a>(
        &'a self,
        input: PortalEnrollAccountInput<'a>,
    ) -> PortalFuture<'a, PortalEnrollAccountOutcome> {
        let name = input.name.to_owned();
        let password = input.password.to_owned();
        let token = input.token.to_owned();
        let continuation = input.continuation.to_owned();
        Box::pin(async move {
            let now = self.clock.now().get();
            let claims = match verify_enroll_token(&self.secret, &token, now) {
                Ok(claims) => claims,
                Err(error) => return Ok(legal_enroll_rejected(&error)),
            };
            if !continuation.starts_with("/legal-portal/continue?") || continuation.chars().count() > 4096 {
                return Ok(legal_enroll_rejected(&continuation_invalid()));
            }
            let Some(pool) = self.pool_for_slug(&claims.slug) else {
                return Ok(legal_enroll_rejected(&token_invalid()));
            };
            let row = sqlx::query(LEGAL_ENROLL_ACCOUNT_SHARE_SQL)
                .bind(&claims.share_id)
                .bind(now)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| enroll_unavailable());
            let row = match row {
                Ok(row) => row,
                Err(error) => return Ok(legal_enroll_rejected(&error)),
            };
            let Some(row) = row else {
                return Ok(legal_enroll_rejected(&share_unavailable()));
            };
            let email: String = match row.try_get("email") {
                Ok(email) => email,
                Err(_) => return Ok(legal_enroll_rejected(&enroll_unavailable())),
            };
            Ok(legal_enroll_with_email(
                self.credentials.as_ref(),
                &name,
                &password,
                &token,
                &continuation,
                &email,
            )
            .await)
        })
    }
}

/// One sensitive enrollment message for the transport port, mirroring
/// the customer-portal `PortalEmail` shape: the delivery key is the
/// idempotency key the wave-1 application built
/// (`legal-enrollment-{share_id}-{token[..16]}`), passed through
/// verbatim — never rebuilt here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalEnrollEmailMessage {
    pub delivery_key: String,
    pub recipient: String,
    pub subject: String,
    pub text: String,
}

/// The sensitive-email transport behind `PortalEnrollEmail`: live
/// Resend delivery or the sandbox encrypted-receipt store (the
/// customer-authority precedent types), supplied by composition.
/// A transport error propagates unchanged to the enroll caller.
pub trait LegalEnrollEmailTransport: Send + Sync {
    fn deliver<'a>(&'a self, message: LegalEnrollEmailMessage) -> PortalFuture<'a, ()>;
}

/// Fail-closed transport: no provider is configured. Mirrors the
/// customer-portal `UnconfiguredPortalInvitationEmail`.
pub struct UnconfiguredLegalEnrollEmailTransport;

impl LegalEnrollEmailTransport for UnconfiguredLegalEnrollEmailTransport {
    fn deliver<'a>(&'a self, _: LegalEnrollEmailMessage) -> PortalFuture<'a, ()> {
        Box::pin(async move { Err(email_not_configured()) })
    }
}

/// The `PortalEnrollEmail` port over a composition transport: field-for-
/// field mapping (`to` -> recipient), delivery key preserved verbatim.
pub struct PortalEnrollEmailAdapter {
    transport: Arc<dyn LegalEnrollEmailTransport>,
}

impl PortalEnrollEmailAdapter {
    pub fn new(transport: Arc<dyn LegalEnrollEmailTransport>) -> Self {
        Self { transport }
    }

    pub fn from_transport<T>(transport: Arc<T>) -> Self
    where
        T: LegalEnrollEmailTransport + 'static,
    {
        Self { transport }
    }

    /// The fail-closed adapter: every send is `EMAIL_NOT_CONFIGURED`.
    pub fn unconfigured() -> Self {
        Self {
            transport: Arc::new(UnconfiguredLegalEnrollEmailTransport),
        }
    }
}

impl PortalEnrollEmail for PortalEnrollEmailAdapter {
    fn send<'a>(&'a self, input: &'a PortalEnrollEmailInput<'a>) -> PortalFuture<'a, ()> {
        let message = LegalEnrollEmailMessage {
            delivery_key: input.delivery_key.to_owned(),
            recipient: input.to.to_owned(),
            subject: input.subject.to_owned(),
            text: input.text.to_owned(),
        };
        self.transport.deliver(message)
    }
}

/// One reviewed email port for legal enrollment, mirroring the
/// customer-portal worker's `email_port` selection: sandbox when the
/// sandbox adapter is requested (a missing sandbox transport fails
/// closed — it never falls back to live), else the live transport when
/// the Resend pair is configured, else fail-closed unconfigured.
/// Composition builds the transports and passes `resend_pair_configured`
/// here as `live.is_some()` authority.
pub fn email_port(
    sandbox_requested: bool,
    sandbox: Option<Arc<dyn LegalEnrollEmailTransport>>,
    live: Option<Arc<dyn LegalEnrollEmailTransport>>,
) -> PortalEnrollEmailAdapter {
    if sandbox_requested {
        return match sandbox {
            Some(transport) => PortalEnrollEmailAdapter::new(transport),
            None => PortalEnrollEmailAdapter::unconfigured(),
        };
    }
    match live {
        Some(transport) => PortalEnrollEmailAdapter::new(transport),
        None => PortalEnrollEmailAdapter::unconfigured(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use erpx_platform_shared_server::public::TimestampMillis;
    use std::{sync::Mutex, time::Duration};

    const SECRET: &[u8] = b"test-secret";
    const NOW_MS: i64 = 1_700_000_000_000;

    struct FixedClock(i64);
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    fn b64url_encode(bytes: &[u8]) -> String {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b = |index: usize| u32::from(*chunk.get(index).unwrap_or(&0));
            let triple = (b(0) << 16) | (b(1) << 8) | b(2);
            out.push(ALPHABET[(triple >> 18) as usize & 63] as char);
            out.push(ALPHABET[(triple >> 12) as usize & 63] as char);
            if chunk.len() > 1 {
                out.push(ALPHABET[(triple >> 6) as usize & 63] as char);
            }
            if chunk.len() > 2 {
                out.push(ALPHABET[triple as usize & 63] as char);
            }
        }
        out
    }

    fn mint(secret: &[u8], alg: &str, payload: serde_json::Value) -> String {
        let header = b64url_encode(serde_json::json!({"alg": alg}).to_string().as_bytes());
        let body = b64url_encode(payload.to_string().as_bytes());
        let signing = format!("{header}.{body}");
        let signature = b64url_encode(&hmac_sha256(secret, signing.as_bytes()));
        format!("{signing}.{signature}")
    }

    fn valid_payload(slug: &str) -> serde_json::Value {
        serde_json::json!({
            "aud": ENROLLMENT_AUDIENCE,
            "exp": NOW_MS / 1000 + 3600,
            "slug": slug,
            "shareId": "share-1",
        })
    }

    fn valid_token(slug: &str) -> String {
        mint(SECRET, "HS256", valid_payload(slug))
    }

    #[test]
    fn token_verification_round_trips_and_rejects_every_step() {
        let claims = verify_enroll_token(SECRET, &valid_token("acme"), NOW_MS).expect("valid");
        assert_eq!(claims.slug, "acme");
        assert_eq!(claims.share_id, "share-1");
        let rejected = |token: &str| {
            let error = verify_enroll_token(SECRET, token, NOW_MS).unwrap_err();
            assert_eq!(error.code, "LEGAL_ENROLLMENT_TOKEN_INVALID");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        };
        rejected("not-a-token");
        rejected(&mint(b"wrong-secret", "HS256", valid_payload("acme")));
        rejected(&mint(SECRET, "RS256", valid_payload("acme")));
        let mut wrong_aud = valid_payload("acme");
        wrong_aud["aud"] = serde_json::json!("erpx-other");
        rejected(&mint(SECRET, "HS256", wrong_aud));
        let mut expired = valid_payload("acme");
        expired["exp"] = serde_json::json!(NOW_MS / 1000);
        rejected(&mint(SECRET, "HS256", expired));
        let mut no_exp = valid_payload("acme");
        no_exp.as_object_mut().unwrap().remove("exp");
        rejected(&mint(SECRET, "HS256", no_exp));
        let mut empty_slug = valid_payload("acme");
        empty_slug["slug"] = serde_json::json!("");
        rejected(&mint(SECRET, "HS256", empty_slug));
        let mut long_share = valid_payload("acme");
        long_share["shareId"] = serde_json::json!("x".repeat(201));
        rejected(&mint(SECRET, "HS256", long_share));
        rejected(&format!("{}.extra", valid_token("acme")));
        rejected(&"a".repeat(ENROLL_TOKEN_MAX_LEN + 1));
    }

    #[tokio::test]
    async fn hs256_verifier_adapter_uses_secret_and_clock() {
        let verifier =
            Hs256PortalEnrollTokenVerify::new(SECRET.to_vec(), Arc::new(FixedClock(NOW_MS)))
                .expect("verifier");
        let claims = verifier.verify(&valid_token("acme")).await.expect("claims");
        assert_eq!(claims.slug, "acme");
        let error = verifier.verify("bad").await.unwrap_err();
        assert_eq!(error.code, "LEGAL_ENROLLMENT_TOKEN_INVALID");
        let empty = Hs256PortalEnrollTokenVerify::new(Vec::new(), Arc::new(FixedClock(0)));
        assert_eq!(
            empty.err().expect("empty secret").code,
            "LEGAL_PORTAL_CONFIG_INVALID"
        );
    }

    #[tokio::test]
    async fn static_resolver_matches_slug_or_holding_id() {
        let resolver = StaticPortalEnrollHoldingResolve::new(vec![
            ("holding-1".into(), "acme".into()),
            ("holding-2".into(), "northstar".into()),
        ])
        .expect("resolver");
        assert_eq!(resolver.resolve_key("acme").as_deref(), Some("holding-1"));
        assert_eq!(
            resolver.resolve_key("holding-2").as_deref(),
            Some("holding-2")
        );
        assert_eq!(resolver.resolve_key("nope"), None);
        let key = resolver.holding_key("acme").await.expect("key");
        assert_eq!(key, "holding-1");
        let error = resolver.holding_key("nope").await.unwrap_err();
        assert_eq!(error.code, "LEGAL_ENROLLMENT_TOKEN_INVALID");
        for entries in [
            Vec::new(),
            vec![
                ("holding-1".into(), "acme".into()),
                ("holding-2".into(), "acme".into()),
            ],
            vec![
                ("holding-1".into(), "acme".into()),
                ("holding-1".into(), "other".into()),
            ],
            vec![("".into(), "acme".into())],
            vec![("holding-1".into(), "".into())],
        ] {
            let error = StaticPortalEnrollHoldingResolve::new(entries)
                .err()
                .expect("invalid registration");
            assert_eq!(error.code, "LEGAL_PORTAL_CONFIG_INVALID");
        }
    }

    #[test]
    fn email_pair_gate_matches_the_retired_route() {
        assert!(enroll_email_configured(Some("key"), Some("from")));
        assert!(resend_pair_configured(Some("key"), Some("from")));
        for (key, from) in [
            (None, None),
            (Some(""), Some("from")),
            (Some("key"), Some("")),
            (Some("key"), None),
            (None, Some("from")),
        ] {
            assert!(!enroll_email_configured(key, from), "{key:?} {from:?}");
        }
    }

    #[test]
    fn rejected_mapping_matches_the_mounted_handler() {
        for (kind, status) in [
            (FailureKind::InvalidInput, 422),
            (FailureKind::Unauthenticated, 401),
            (FailureKind::Forbidden, 403),
            (FailureKind::NotFound, 404),
            (FailureKind::Conflict, 409),
            (FailureKind::Unavailable, 503),
        ] {
            assert_eq!(legal_enroll_status(kind), status);
        }
        let error = BusinessError::invalid("SOME_CODE", "Some message.");
        let PortalEnrollAccountOutcome::Rejected { status, body } = legal_enroll_rejected(&error)
        else {
            panic!("rejected");
        };
        assert_eq!(status, 422);
        let body: serde_json::Value = serde_json::from_str(&body).expect("json");
        assert_eq!(body["error"]["code"], "SOME_CODE");
        assert_eq!(body["error"]["message"], "Some message.");
        assert_eq!(LEGAL_ENROLL_ACCOUNT_SHARE_SQL.matches('$').count(), 2);
        assert!(LEGAL_ENROLL_ACCOUNT_SHARE_SQL.contains("s.expires_at>$2"));
        assert!(!LEGAL_ENROLL_ACCOUNT_SHARE_SQL.contains('?'));
    }

    struct FakeCredentials {
        result: Result<String, BusinessError>,
        calls: Mutex<Vec<(String, String, String, String, String)>>,
    }

    impl FakeCredentials {
        fn new(result: Result<String, BusinessError>) -> Self {
            Self {
                result,
                calls: Mutex::new(Vec::new()),
            }
        }
    }

    impl LegalEnrollCredentials for FakeCredentials {
        fn sign_up_legal<'a>(
            &'a self,
            name: &'a str,
            email: &'a str,
            password: &'a str,
            token: &'a str,
            continuation: &'a str,
        ) -> PortalFuture<'a, String> {
            self.calls.lock().unwrap().push((
                name.to_owned(),
                email.to_owned(),
                password.to_owned(),
                token.to_owned(),
                continuation.to_owned(),
            ));
            let result: Result<String, BusinessError> = self.result.clone();
            Box::pin(async move { result })
        }
    }

    #[tokio::test]
    async fn with_email_maps_created_invalid_and_rejected() {
        let continuation = "/legal-portal/continue?holding=acme&share=share-1";
        let ok = FakeCredentials::new(Ok("verification-token".into()));
        let outcome = legal_enroll_with_email(
            &ok,
            "Reader One",
            "password-12345",
            "token-1",
            continuation,
            "reader@example.test",
        )
        .await;
        assert_eq!(
            outcome,
            PortalEnrollAccountOutcome::Created {
                verification_token: "verification-token".into(),
                callback_url: continuation.into(),
            }
        );
        assert_eq!(
            *ok.calls.lock().unwrap(),
            vec![(
                "Reader One".into(),
                "reader@example.test".into(),
                "password-12345".into(),
                "token-1".into(),
                continuation.into(),
            )]
        );
        let empty = FakeCredentials::new(Ok(String::new()));
        assert_eq!(
            legal_enroll_with_email(&empty, "N", "p", "t", continuation, "e@x.test").await,
            PortalEnrollAccountOutcome::InvalidReply
        );
        let denied = FakeCredentials::new(Err(BusinessError::invalid(
            "INVALID_ACCOUNT_NAME",
            "Enter a name.",
        )));
        assert_eq!(
            legal_enroll_with_email(&denied, "N", "p", "t", continuation, "e@x.test").await,
            PortalEnrollAccountOutcome::Rejected {
                status: 422,
                body:
                    "{\"error\":{\"code\":\"INVALID_ACCOUNT_NAME\",\"message\":\"Enter a name.\"}}"
                        .into(),
            }
        );
    }

    async fn lazy_pool() -> DatabasePool {
        let config =
            DatabaseConfig::from_url("postgres://erpx:erpx@127.0.0.1:1/erpx_enroll_ports_test")
                .expect("config");
        connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_millis(100),
            },
        )
        .expect("lazy pool must not connect eagerly")
    }

    async fn account_adapter(
        credentials: Arc<FakeCredentials>,
    ) -> PoolLegalEnrollAccount<FakeCredentials> {
        PoolLegalEnrollAccount::new(
            credentials,
            SECRET.to_vec(),
            Arc::new(FixedClock(NOW_MS)),
            vec![("holding-1".into(), "acme".into(), lazy_pool().await)],
        )
        .expect("adapter")
    }

    fn enroll_input<'a>(token: &'a str, continuation: &'a str) -> PortalEnrollAccountInput<'a> {
        PortalEnrollAccountInput {
            token,
            name: "Reader One",
            password: "password-12345",
            continuation,
        }
    }

    #[tokio::test]
    async fn account_adapter_rejects_before_touching_credentials() {
        let credentials = Arc::new(FakeCredentials::new(Ok("vt".into())));
        let adapter = account_adapter(credentials.clone()).await;
        let continuation = "/legal-portal/continue?holding=acme&share=share-1";
        let bad_token = adapter
            .create(enroll_input("bad", continuation))
            .await
            .expect("outcome");
        assert!(matches!(
            &bad_token,
            PortalEnrollAccountOutcome::Rejected { status, .. } if *status == 422
        ));
        assert!(bad_token_body(&bad_token).contains("LEGAL_ENROLLMENT_TOKEN_INVALID"));
        let open_continuation = adapter
            .create(enroll_input(&valid_token("acme"), "/legal-portal/acme"))
            .await
            .expect("outcome");
        assert!(matches!(
            &open_continuation,
            PortalEnrollAccountOutcome::Rejected { status, .. } if *status == 422
        ));
        assert!(
            bad_token_body(&open_continuation).contains("LEGAL_ENROLLMENT_CONTINUATION_INVALID")
        );
        let unknown = adapter
            .create(enroll_input(&valid_token("nope"), continuation))
            .await
            .expect("outcome");
        assert!(bad_token_body(&unknown).contains("LEGAL_ENROLLMENT_TOKEN_INVALID"));
        assert!(credentials.calls.lock().unwrap().is_empty());
    }

    fn bad_token_body(outcome: &PortalEnrollAccountOutcome) -> String {
        match outcome {
            PortalEnrollAccountOutcome::Rejected { body, .. } => body.clone(),
            other => panic!("expected rejected, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn account_adapter_maps_pool_failure_to_the_ingress_503() {
        let credentials = Arc::new(FakeCredentials::new(Ok("vt".into())));
        let adapter = account_adapter(credentials.clone()).await;
        let outcome = adapter
            .create(enroll_input(
                &valid_token("acme"),
                "/legal-portal/continue?holding=acme&share=share-1",
            ))
            .await
            .expect("outcome");
        assert_eq!(
            outcome,
            PortalEnrollAccountOutcome::Rejected {
                status: 503,
                body: "{\"error\":{\"code\":\"LEGAL_ENROLLMENT_UNAVAILABLE\",\"message\":\"The Legal invitation is unavailable.\"}}".into(),
            }
        );
        assert!(credentials.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn account_adapter_rejects_empty_secret_and_empty_holdings() {
        let credentials = Arc::new(FakeCredentials::new(Ok("vt".into())));
        let pool = lazy_pool().await;
        let no_secret = PoolLegalEnrollAccount::new(
            credentials.clone(),
            Vec::new(),
            Arc::new(FixedClock(0)),
            vec![("holding-1".into(), "acme".into(), pool.clone())],
        );
        assert_eq!(
            no_secret.err().expect("empty secret").code,
            "LEGAL_PORTAL_CONFIG_INVALID"
        );
        let no_holdings = PoolLegalEnrollAccount::new(
            credentials,
            SECRET.to_vec(),
            Arc::new(FixedClock(0)),
            Vec::new(),
        );
        assert_eq!(
            no_holdings.err().expect("empty holdings").code,
            "LEGAL_PORTAL_CONFIG_INVALID"
        );
    }

    struct RecordingTransport {
        sent: Arc<Mutex<Vec<LegalEnrollEmailMessage>>>,
        fail: bool,
    }

    impl LegalEnrollEmailTransport for RecordingTransport {
        fn deliver<'a>(&'a self, message: LegalEnrollEmailMessage) -> PortalFuture<'a, ()> {
            self.sent.lock().unwrap().push(message);
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "EMAIL_DELIVERY_FAILED",
                        "The invitation email provider did not accept this message.",
                    ))
                } else {
                    Ok(())
                }
            })
        }
    }

    fn recording_transport(
        fail: bool,
    ) -> (
        Arc<dyn LegalEnrollEmailTransport>,
        Arc<Mutex<Vec<LegalEnrollEmailMessage>>>,
    ) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let transport: Arc<dyn LegalEnrollEmailTransport> = Arc::new(RecordingTransport {
            sent: sent.clone(),
            fail,
        });
        (transport, sent)
    }

    fn email_input() -> PortalEnrollEmailInput<'static> {
        PortalEnrollEmailInput {
            to: "reader@example.test",
            subject: "Verify your ERPX email",
            text: "Verify your ERPX email\n\nhttps://example.test/verify\n\nIf you did not request this, you can ignore this email.",
            delivery_key: "legal-enrollment-share-1-0123456789abcdef",
        }
    }

    #[tokio::test]
    async fn email_adapter_maps_fields_verbatim_and_propagates_errors() {
        let (transport, sent) = recording_transport(false);
        let adapter = PortalEnrollEmailAdapter::new(transport);
        adapter.send(&email_input()).await.expect("sent");
        assert_eq!(
            *sent.lock().unwrap(),
            vec![LegalEnrollEmailMessage {
                delivery_key: "legal-enrollment-share-1-0123456789abcdef".into(),
                recipient: "reader@example.test".into(),
                subject: "Verify your ERPX email".into(),
                text: email_input().text.into(),
            }]
        );
        let (failing, _) = recording_transport(true);
        let error = PortalEnrollEmailAdapter::new(failing)
            .send(&email_input())
            .await
            .unwrap_err();
        assert_eq!(error.code, "EMAIL_DELIVERY_FAILED");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn email_port_selection_mirrors_the_worker() {
        let (sandbox, sandbox_sent) = recording_transport(false);
        let (live, live_sent) = recording_transport(false);
        let selected = email_port(true, Some(sandbox), Some(live));
        selected.send(&email_input()).await.expect("sandbox send");
        assert_eq!(sandbox_sent.lock().unwrap().len(), 1);
        assert!(live_sent.lock().unwrap().is_empty());

        // Sandbox requested but unavailable fails closed; it never
        // falls back to the live transport.
        let (live, live_sent) = recording_transport(false);
        let selected = email_port(true, None, Some(live));
        let error = selected.send(&email_input()).await.unwrap_err();
        assert_eq!(error.code, "EMAIL_NOT_CONFIGURED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            error.message,
            "Configure the invitation email provider before retrying."
        );
        assert!(live_sent.lock().unwrap().is_empty());

        let (live, live_sent) = recording_transport(false);
        let selected = email_port(false, None, Some(live));
        selected.send(&email_input()).await.expect("live send");
        assert_eq!(live_sent.lock().unwrap().len(), 1);

        let selected = email_port(false, None, None);
        let error = selected.send(&email_input()).await.unwrap_err();
        assert_eq!(error.code, "EMAIL_NOT_CONFIGURED");

        let error = PortalEnrollEmailAdapter::unconfigured()
            .send(&email_input())
            .await
            .unwrap_err();
        assert_eq!(error.code, "EMAIL_NOT_CONFIGURED");
    }
}
