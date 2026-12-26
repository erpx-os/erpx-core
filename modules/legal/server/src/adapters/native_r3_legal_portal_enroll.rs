//! Postgres persistence for the Legal portal enrollment ports plus the
//! native enrollment-continuation recheck read.
//!
//! Wave-1 (`native_r3_legal_portal`) landed the enroll ports and router
//! behind `Unavailable*` stubs; this sibling module supplies the
//! owner-local implementations composition can pin later without editing
//! those files:
//!
//! - `PgPortalEnrollAccess`: verifies the enrollment token through the
//!   composition-supplied verifier port (HS256 + audience, the retired
//!   `enrollmentAccess` JWT check), resolves the token slug to its Holding
//!   pool key through the composition-supplied binding port, then reads the
//!   unclaimed share (`legal_rd_enrollment_share_*`) on that Holding's pool.
//! - `PgPortalEnrollAttempt`: executes the retired
//!   `legal_enrollment_attempt` upsert (`legal_wave3.rs`, `?` binds
//!   transliterated to `$n`) on the pool the access read resolved.
//! - `PgPortalEnrollmentRecheck`: the continuation recheck read
//!   (`legal_rd_enrollment_continuation_*`) for the verified central
//!   account against the retained original share.
//!
//! The attempt trait carries no pool/context key (wave-1 froze
//! `PortalEnrollAttempt::attempt(share_id, ..)`), so the pool key is
//! plumbed through a shared `PortalEnrollPoolKeys` registry: the access
//! read records `share_id -> context_key` for the Holding it resolved, and
//! the attempt write looks the key up before touching any pool. Unknown
//! shares fail closed; an attempt never guesses a Holding. Composition
//! builds one registry and passes a clone to both owners.
//!
//! Account creation (`/api/v1/account/legal-enrollment`, identity-access)
//! and the sensitive verification email (`sendBetaEmail`, manage-erpx)
//! stay composition-supplied ports; they are not Postgres persistence and
//! no Rust client for either exists in their owner crates yet.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use sqlx::Row;

use super::native_r3_legal_portal::{
    ENROLL_OPERATION, PURCHASE_PREDICATE_OPEN, PortalActor, PortalContinueSource,
    PortalEnrollAccess, PortalEnrollAccount, PortalEnrollAttempt, PortalEnrollEmail,
    PortalEnrollInvite, PortalEnrollPorts, PortalEnrollReceipt, PortalFuture,
    UnavailablePortalEnrollReceipt, portal_continue_target, valid_predicate,
};

fn config_invalid() -> BusinessError {
    BusinessError::invalid(
        "LEGAL_PORTAL_CONFIG_INVALID",
        "Use exact distinct per-Holding portal pools.",
    )
}

fn pool_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PORTAL_READ_UNAVAILABLE",
        "The shared Legal collection could not be read.",
    )
}

fn corrupt() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PORTAL_CORRUPT_RECORD",
        "The shared Legal record is corrupt.",
    )
}

/// Token/share failure, exactly the retired `enrollmentAccess` 404s. The
/// access port maps every verification, claim and binding failure here so
/// invite facts (including whether a slug exists) never leak.
fn invitation_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_INVITATION_UNAVAILABLE",
        "Invitation expired or unavailable.",
    )
}

fn share_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_INVITATION_UNAVAILABLE",
        "Invitation expired or already accepted.",
    )
}

fn pools_for_holdings(
    entries: Vec<(String, DatabasePool)>,
) -> Result<BTreeMap<String, DatabasePool>, BusinessError> {
    let mut pools = BTreeMap::new();
    for (holding_id, pool) in entries {
        if holding_id.is_empty() || pools.insert(holding_id, pool).is_some() {
            return Err(config_invalid());
        }
    }
    if pools.is_empty() {
        return Err(config_invalid());
    }
    Ok(pools)
}

/// Splice a validated purchase predicate into the fixed `WHERE TRUE AND`
/// slot, exactly like the portal share reads.
fn purchase_sql(template: &str, predicate: &str) -> Result<String, BusinessError> {
    if !valid_predicate(predicate) {
        return Err(pool_unavailable());
    }
    Ok(template.replacen("WHERE TRUE AND", &format!("WHERE {predicate} AND"), 1))
}

/// Shared `share_id -> Holding pool key` registry plumbing the attempt
/// write to the pool the enrollment access read resolved. See the module
/// doc: the frozen attempt trait has no key parameter, so this registry
/// is the owner-local carrier. One registry per process mount; composition
/// passes clones to `PgPortalEnrollAccess` and `PgPortalEnrollAttempt`.
#[derive(Default)]
pub struct PortalEnrollPoolKeys {
    keys: Mutex<BTreeMap<String, String>>,
}

impl PortalEnrollPoolKeys {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the Holding pool key a verified invite resolved to.
    pub fn record(&self, share_id: &str, context_key: &str) {
        if share_id.is_empty() || context_key.is_empty() {
            return;
        }
        let mut keys = self.keys.lock().unwrap_or_else(|e| e.into_inner());
        keys.insert(share_id.to_owned(), context_key.to_owned());
    }

    pub fn key_for(&self, share_id: &str) -> Option<String> {
        let keys = self.keys.lock().unwrap_or_else(|e| e.into_inner());
        keys.get(share_id).cloned()
    }
}

/// Claims the composition token verifier extracts after HS256 signature,
/// audience (`ENROLLMENT_AUDIENCE`) and expiry checks — the retired
/// `legalEnrollmentClaims` shape (`{slug, shareId}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalEnrollClaims {
    pub slug: String,
    pub share_id: String,
}

/// JWT verification for enrollment tokens: composition supplies the
/// secret-backed verifier (the retired `jwtVerify` with
/// `BETTER_AUTH_SECRET`). Any error is mapped by the access port to the
/// retired 404 `LEGAL_INVITATION_UNAVAILABLE`.
pub trait PortalEnrollTokenVerify: Send + Sync {
    fn verify<'a>(&'a self, token: &'a str) -> PortalFuture<'a, PortalEnrollClaims>;
}

/// Slug -> Holding binding resolution: composition supplies the
/// `holdingBindingBySlug` lookup and returns the Holding id used as the
/// pool dispatch key (`PortalVerified.context_key` in the portal reads).
/// Any error is mapped by the access port to the retired 404, fail-closed.
pub trait PortalEnrollHoldingResolve: Send + Sync {
    fn holding_key<'a>(&'a self, slug: &'a str) -> PortalFuture<'a, String>;
}

/// The unclaimed-share read (`legal_rd_enrollment_share_open`): the
/// purchase slot is the trailing `WHERE TRUE AND`, spliced exactly like
/// the portal share reads. Binds: share id, `now` (the retired read bound
/// `Date.now()`; the expiry clock is caller-supplied here so the statement
/// stays byte-stable).
pub const ENROLL_SHARE_SQL: &str = concat!(
    "SELECT s.email,s.id FROM legal_shares s ",
    "JOIN legal_items i ON i.id=s.item_id ",
    "JOIN legal_documents d ON d.id=s.document_id AND d.item_id=i.id ",
    "JOIN legal_settings c ON c.company_id=i.company_id AND c.enabled ",
    "WHERE TRUE AND s.id=$1 AND s.user_id IS NULL AND s.revoked_at IS NULL ",
    "AND s.expires_at>$2 ",
    "AND NOT EXISTS(SELECT 1 FROM legal_destructions destruction ",
    "WHERE destruction.item_id=i.id AND destruction.state IN ('executing','completed'))"
);

/// The enrollment-share statement under `predicate` (open or enforced).
pub fn enroll_share_sql(predicate: &str) -> Result<String, BusinessError> {
    purchase_sql(ENROLL_SHARE_SQL, predicate)
}

pub const ENROLL_SHARE_RETAINED_SQL: &str = concat!(
    "SELECT s.email,s.id FROM legal_shares s ",
    "JOIN legal_items i ON i.id=s.item_id ",
    "JOIN legal_documents d ON d.id=s.document_id AND d.item_id=i.id ",
    "JOIN legal_settings c ON c.company_id=i.company_id AND c.enabled ",
    "WHERE TRUE AND s.id=$1 AND s.revoked_at IS NULL ",
    "AND s.expires_at>$2 ",
    "AND NOT EXISTS(SELECT 1 FROM legal_destructions destruction ",
    "WHERE destruction.item_id=i.id AND destruction.state IN ('executing','completed'))"
);

pub fn enroll_share_retained_sql(predicate: &str) -> Result<String, BusinessError> {
    purchase_sql(ENROLL_SHARE_RETAINED_SQL, predicate)
}

/// Verify the token and resolve its Holding pool key. Every failure —
/// bad signature/audience/expiry, malformed claims, unknown slug — is the
/// retired 404 `LEGAL_INVITATION_UNAVAILABLE`; nothing about which step
/// failed reaches the caller.
async fn resolve_invite<V, R>(
    verifier: &V,
    resolver: &R,
    token: &str,
) -> Result<(PortalEnrollClaims, String), BusinessError>
where
    V: PortalEnrollTokenVerify + ?Sized,
    R: PortalEnrollHoldingResolve + ?Sized,
{
    let claims = verifier
        .verify(token)
        .await
        .map_err(|_| invitation_unavailable())?;
    if claims.slug.is_empty() || claims.share_id.is_empty() {
        return Err(invitation_unavailable());
    }
    let context_key = resolver
        .holding_key(&claims.slug)
        .await
        .map_err(|_| invitation_unavailable())?;
    if context_key.is_empty() {
        return Err(invitation_unavailable());
    }
    Ok((claims, context_key))
}

/// Postgres enrollment access: token verification and slug resolution are
/// composition ports; the share read is this owner's SQL on the resolved
/// Holding's pool. `email_configured` is composition-resolved (the retired
/// route required both `RESEND_API_KEY` and `RESEND_FROM` non-empty before
/// counting an attempt).
pub struct PgPortalEnrollAccess<V, R> {
    pools: BTreeMap<String, DatabasePool>,
    verifier: Arc<V>,
    resolver: Arc<R>,
    clock: Arc<dyn Clock + Send + Sync>,
    keys: Arc<PortalEnrollPoolKeys>,
    email_configured: bool,
    predicate: String,
}

impl<V, R> PgPortalEnrollAccess<V, R> {
    pub fn new(
        entries: Vec<(String, DatabasePool)>,
        verifier: Arc<V>,
        resolver: Arc<R>,
        clock: Arc<dyn Clock + Send + Sync>,
        keys: Arc<PortalEnrollPoolKeys>,
        email_configured: bool,
    ) -> Result<Self, BusinessError> {
        Self::with_predicate(
            entries,
            verifier,
            resolver,
            clock,
            keys,
            email_configured,
            PURCHASE_PREDICATE_OPEN.to_owned(),
        )
    }

    pub fn with_predicate(
        entries: Vec<(String, DatabasePool)>,
        verifier: Arc<V>,
        resolver: Arc<R>,
        clock: Arc<dyn Clock + Send + Sync>,
        keys: Arc<PortalEnrollPoolKeys>,
        email_configured: bool,
        predicate: String,
    ) -> Result<Self, BusinessError> {
        if !valid_predicate(&predicate) {
            return Err(config_invalid());
        }
        Ok(Self {
            pools: pools_for_holdings(entries)?,
            verifier,
            resolver,
            clock,
            keys,
            email_configured,
            predicate,
        })
    }
}

impl<V, R> PgPortalEnrollAccess<V, R>
where
    V: PortalEnrollTokenVerify,
    R: PortalEnrollHoldingResolve,
{
    async fn read_invite(
        &self,
        token: &str,
        retained: bool,
    ) -> Result<PortalEnrollInvite, BusinessError> {
        let (claims, context_key) =
            resolve_invite(self.verifier.as_ref(), self.resolver.as_ref(), token).await?;
        let pool = self
            .pools
            .get(&context_key)
            .cloned()
            .ok_or_else(pool_unavailable)?;
        let sql = if retained {
            enroll_share_retained_sql(&self.predicate)?
        } else {
            enroll_share_sql(&self.predicate)?
        };
        let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(claims.share_id.clone())
            .bind(self.clock.now().get())
            .fetch_optional(pool.raw())
            .await
            .map_err(|_| pool_unavailable())?
            .ok_or_else(share_missing)?;
        let email: String = row.try_get("email").map_err(|_| corrupt())?;
        let share_id: String = row.try_get("id").map_err(|_| corrupt())?;
        self.keys.record(&claims.share_id, &context_key);
        self.keys.record(&share_id, &context_key);
        Ok(PortalEnrollInvite {
            slug: claims.slug,
            share_id,
            email,
            email_configured: self.email_configured,
        })
    }
}

impl<V, R> PortalEnrollAccess for PgPortalEnrollAccess<V, R>
where
    V: PortalEnrollTokenVerify,
    R: PortalEnrollHoldingResolve,
{
    fn access<'a>(&'a self, token: &'a str) -> PortalFuture<'a, PortalEnrollInvite> {
        Box::pin(async move { self.read_invite(token, false).await })
    }

    fn access_retained<'a>(&'a self, token: &'a str) -> PortalFuture<'a, PortalEnrollInvite> {
        Box::pin(async move { self.read_invite(token, true).await })
    }
}

/// The hourly attempt upsert (`legal_wave3.rs` `legal_enrollment_attempt`,
/// `?` binds transliterated in order): `$1` share, `$2` window start,
/// `$3` previous window and `$4` previous attempts. The retired caller
/// passes the same `now-3600000` for `$3` and `$4`, exactly as before.
pub const ENROLL_ATTEMPT_SQL: &str = concat!(
    "INSERT INTO legal_enrollment_attempts(share_id,window_start,attempts) VALUES($1,$2,1) ",
    "ON CONFLICT(share_id) DO UPDATE SET ",
    "window_start=CASE WHEN legal_enrollment_attempts.window_start<$3 THEN excluded.window_start ELSE legal_enrollment_attempts.window_start END,",
    "attempts=CASE WHEN legal_enrollment_attempts.window_start<$4 THEN 1 ELSE legal_enrollment_attempts.attempts+1 END ",
    "RETURNING attempts"
);

/// Postgres attempt counter. The pool key comes from the shared
/// `PortalEnrollPoolKeys` registry the access read populated — never from
/// the share id alone — and an unrecorded share fails closed instead of
/// writing to an arbitrary Holding. `attempts` is `integer` in the
/// Holding schema, widened to the trait's `i64`.
pub struct PgPortalEnrollAttempt {
    pools: BTreeMap<String, DatabasePool>,
    keys: Arc<PortalEnrollPoolKeys>,
}

impl PgPortalEnrollAttempt {
    pub fn new(
        entries: Vec<(String, DatabasePool)>,
        keys: Arc<PortalEnrollPoolKeys>,
    ) -> Result<Self, BusinessError> {
        Ok(Self {
            pools: pools_for_holdings(entries)?,
            keys,
        })
    }

    fn pool_for(&self, share_id: &str) -> Result<DatabasePool, BusinessError> {
        let key = self.keys.key_for(share_id).ok_or_else(pool_unavailable)?;
        self.pools.get(&key).cloned().ok_or_else(pool_unavailable)
    }
}

impl PortalEnrollAttempt for PgPortalEnrollAttempt {
    fn attempt<'a>(
        &'a self,
        share_id: &'a str,
        at_ms: i64,
        previous_window_ms: i64,
        previous_attempts_ms: i64,
    ) -> PortalFuture<'a, Option<i64>> {
        let pool = self.pool_for(share_id);
        let share_id = share_id.to_owned();
        Box::pin(async move {
            let pool = pool?;
            let row = sqlx::query(ENROLL_ATTEMPT_SQL)
                .bind(share_id)
                .bind(at_ms)
                .bind(previous_window_ms)
                .bind(previous_attempts_ms)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| pool_unavailable())?;
            match row {
                Some(row) => row
                    .try_get::<i32, _>("attempts")
                    .map(i64::from)
                    .map(Some)
                    .map_err(|_| corrupt()),
                None => Ok(None),
            }
        })
    }
}

pub const ENROLL_RECEIPT_READ_SQL: &str = concat!(
    "SELECT request_hash,result_json FROM command_receipts ",
    "WHERE command_id=$1 AND operation=$2 FOR UPDATE"
);

pub const ENROLL_RECEIPT_INSERT_SQL: &str = concat!(
    "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) ",
    "VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING"
);

pub const ENROLL_RECEIPT_RESULT: &str = "{\"enrolled\":true}";

fn enroll_receipt_id(key: &str) -> String {
    format!("legal-enroll-{key}")
}

fn enroll_receipt_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn receipt_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => pool_unavailable(),
    }
}

pub struct PgPortalEnrollReceipt {
    pools: BTreeMap<String, DatabasePool>,
    keys: Arc<PortalEnrollPoolKeys>,
}

impl PgPortalEnrollReceipt {
    pub fn new(
        entries: Vec<(String, DatabasePool)>,
        keys: Arc<PortalEnrollPoolKeys>,
    ) -> Result<Self, BusinessError> {
        Ok(Self {
            pools: pools_for_holdings(entries)?,
            keys,
        })
    }

    fn pool_for(&self, share_id: &str) -> Result<DatabasePool, BusinessError> {
        let key = self.keys.key_for(share_id).ok_or_else(pool_unavailable)?;
        self.pools.get(&key).cloned().ok_or_else(pool_unavailable)
    }
}

impl PortalEnrollReceipt for PgPortalEnrollReceipt {
    fn lookup<'a>(
        &'a self,
        key: &'a str,
        fingerprint: &'a str,
        share_id: &'a str,
    ) -> PortalFuture<'a, Option<String>> {
        let pool = self.pool_for(share_id);
        let command_id = enroll_receipt_id(key);
        let fingerprint = fingerprint.to_owned();
        Box::pin(async move {
            let pool = pool?;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let command_id = command_id.clone();
                    let fingerprint = fingerprint.clone();
                    Box::pin(async move {
                        let row = sqlx::query(ENROLL_RECEIPT_READ_SQL)
                            .bind(command_id.as_str())
                            .bind(ENROLL_OPERATION)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| PgTransactionError::Business(pool_unavailable()))?;
                        let Some(row) = row else { return Ok(None) };
                        let saved: String = row
                            .try_get("request_hash")
                            .map_err(|_| PgTransactionError::Business(pool_unavailable()))?;
                        if saved != fingerprint {
                            return Err(PgTransactionError::Business(
                                enroll_receipt_conflict(),
                            ));
                        }
                        let raw: Option<String> = row
                            .try_get("result_json")
                            .map_err(|_| PgTransactionError::Business(pool_unavailable()))?;
                        let text =
                            raw.ok_or_else(|| PgTransactionError::Business(pool_unavailable()))?;
                        if serde_json::from_str::<serde_json::Value>(&text).is_err() {
                            return Err(PgTransactionError::Business(pool_unavailable()));
                        }
                        Ok(Some(text))
                    })
                })
                .await
                .map_err(receipt_business)
        })
    }

    fn commit<'a>(
        &'a self,
        key: &'a str,
        fingerprint: &'a str,
        share_id: &'a str,
        at_ms: i64,
    ) -> PortalFuture<'a, ()> {
        let pool = self.pool_for(share_id);
        let command_id = enroll_receipt_id(key);
        let fingerprint = fingerprint.to_owned();
        let share_id = share_id.to_owned();
        Box::pin(async move {
            let pool = pool?;
            let authority = serde_json::json!({
                "operation": ENROLL_OPERATION,
                "shareId": share_id.as_str(),
            })
            .to_string();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let command_id = command_id.clone();
                    let fingerprint = fingerprint.clone();
                    let share_id = share_id.clone();
                    let authority = authority.clone();
                    Box::pin(async move {
                        let inserted = sqlx::query(ENROLL_RECEIPT_INSERT_SQL)
                            .bind(command_id.as_str())
                            .bind(ENROLL_OPERATION)
                            .bind(share_id.as_str())
                            .bind(fingerprint.as_str())
                            .bind(share_id.as_str())
                            .bind(ENROLL_RECEIPT_RESULT)
                            .bind(at_ms)
                            .bind(authority.as_str())
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| PgTransactionError::Business(pool_unavailable()))?
                            .rows_affected();
                        if inserted == 1 {
                            return Ok(());
                        }
                        let row = sqlx::query(ENROLL_RECEIPT_READ_SQL)
                            .bind(command_id.as_str())
                            .bind(ENROLL_OPERATION)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| PgTransactionError::Business(pool_unavailable()))?;
                        let Some(row) = row else {
                            return Err(PgTransactionError::Business(pool_unavailable()));
                        };
                        let saved: String = row
                            .try_get("request_hash")
                            .map_err(|_| PgTransactionError::Business(pool_unavailable()))?;
                        if saved != fingerprint {
                            return Err(PgTransactionError::Business(
                                enroll_receipt_conflict(),
                            ));
                        }
                        Ok(())
                    })
                })
                .await
                .map_err(receipt_business)
        })
    }
}

/// The continuation recheck read (`legal_rd_enrollment_continuation_open`):
/// the verified central account's email/user against the retained share,
/// purchase slot trailing `WHERE TRUE AND`. Binds: share id, actor email
/// (lowercased by the verifying authority), actor user id. This navigation
/// neither accepts an invitation nor records consent.
pub const ENROLLMENT_CONTINUATION_SQL: &str = concat!(
    "SELECT s.id FROM legal_shares s ",
    "JOIN legal_items i ON i.id=s.item_id ",
    "JOIN legal_documents d ON d.id=s.document_id AND d.item_id=i.id ",
    "JOIN legal_settings settings ON settings.company_id=i.company_id AND settings.enabled ",
    "WHERE TRUE AND s.id=$1 AND lower(s.email)=$2 AND (s.user_id IS NULL OR s.user_id=$3) ",
    "AND s.revoked_at IS NULL ",
    "AND s.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint ",
    "AND NOT EXISTS(SELECT 1 FROM legal_destructions destruction ",
    "WHERE destruction.item_id=i.id AND destruction.state IN ('executing','completed'))"
);

/// The continuation statement under `predicate` (open or enforced).
pub fn enrollment_continuation_sql(predicate: &str) -> Result<String, BusinessError> {
    purchase_sql(ENROLLMENT_CONTINUATION_SQL, predicate)
}

/// Recheck port for `legalEnrollmentContinuation`: returns the source
/// share id when the verified actor still owns the retained share.
pub trait PortalEnrollmentRecheck: Send + Sync {
    fn recheck<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        share_id: &'a str,
    ) -> PortalFuture<'a, Option<String>>;
}

/// Postgres continuation recheck over the per-Holding pools, dispatched
/// by the verified context key exactly like the portal reads.
pub struct PgPortalEnrollmentRecheck {
    pools: BTreeMap<String, DatabasePool>,
    predicate: String,
}

impl PgPortalEnrollmentRecheck {
    pub fn for_holdings(entries: Vec<(String, DatabasePool)>) -> Result<Self, BusinessError> {
        Self::with_predicate(entries, PURCHASE_PREDICATE_OPEN.to_owned())
    }

    pub fn with_predicate(
        entries: Vec<(String, DatabasePool)>,
        predicate: String,
    ) -> Result<Self, BusinessError> {
        if !valid_predicate(&predicate) {
            return Err(config_invalid());
        }
        Ok(Self {
            pools: pools_for_holdings(entries)?,
            predicate,
        })
    }
}

impl PortalEnrollmentRecheck for PgPortalEnrollmentRecheck {
    fn recheck<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        share_id: &'a str,
    ) -> PortalFuture<'a, Option<String>> {
        let pool = self.pools.get(context_key).cloned();
        let sql = enrollment_continuation_sql(&self.predicate);
        let email = actor.email.clone();
        let user_id = actor.user_id.clone();
        let share_id = share_id.to_owned();
        Box::pin(async move {
            let Some(pool) = pool else {
                return Err(pool_unavailable());
            };
            let sql = sql?;
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(share_id)
                .bind(email)
                .bind(user_id)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| pool_unavailable())?;
            match row {
                Some(row) => row.try_get("id").map(Some).map_err(|_| corrupt()),
                None => Ok(None),
            }
        })
    }
}

/// The same Postgres recheck behind the portal's `PortalContinueSource`
/// port (`continue_router`): one read, two shells — the product-bridge
/// JSON recheck here and the account continuation page through
/// `PortalEnrollmentRecheck` above.
impl PortalContinueSource for PgPortalEnrollmentRecheck {
    fn recheck<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        share_id: &'a str,
    ) -> PortalFuture<'a, Option<String>> {
        PortalEnrollmentRecheck::recheck(self, actor, context_key, share_id)
    }
}

/// The retired continuation target:
/// ``/legal-portal/${encodeURIComponent(slug)}?share=${id}`` with the id
/// form-encoded by `URLSearchParams`. The portal-owned
/// [`portal_continue_target`] is the single builder; the product-bridge
/// recheck and the account continuation page share it unchanged.
pub fn enrollment_recheck_target(holding_slug: &str, source_id: &str) -> String {
    portal_continue_target(holding_slug, source_id)
}

/// `legalEnrollmentContinuation` without its HTTP shell: recheck the
/// verified actor against the retained share on the verified Holding and
/// build the portal target, or the retired 404 when the share is gone.
pub async fn portal_enrollment_recheck<S>(
    source: &S,
    actor: &PortalActor,
    context_key: &str,
    holding_slug: &str,
    share_id: &str,
) -> Result<String, BusinessError>
where
    S: PortalEnrollmentRecheck + ?Sized,
{
    match source.recheck(actor, context_key, share_id).await? {
        Some(source_id) => Ok(enrollment_recheck_target(holding_slug, &source_id)),
        None => Err(BusinessError::new(
            FailureKind::NotFound,
            "LEGAL_SHARE_UNAVAILABLE",
            "This share expired or is unavailable.",
        )),
    }
}

/// Assemble the wave-1 enroll port set from the Postgres persistence
/// owners plus composition's account and sensitive-email ports, ready to
/// pin behind `enroll_router` at composition time.
pub fn portal_enroll_ports<V, R>(
    access: PgPortalEnrollAccess<V, R>,
    attempt: PgPortalEnrollAttempt,
    account: Arc<dyn PortalEnrollAccount>,
    email: Arc<dyn PortalEnrollEmail>,
) -> PortalEnrollPorts
where
    V: PortalEnrollTokenVerify + 'static,
    R: PortalEnrollHoldingResolve + 'static,
{
    PortalEnrollPorts {
        access: Arc::new(access),
        attempt: Arc::new(attempt),
        account,
        email,
        receipt: Arc::new(UnavailablePortalEnrollReceipt),
    }
}

pub fn portal_enroll_ports_with_receipt<V, R>(
    access: PgPortalEnrollAccess<V, R>,
    attempt: PgPortalEnrollAttempt,
    account: Arc<dyn PortalEnrollAccount>,
    email: Arc<dyn PortalEnrollEmail>,
    receipt: Arc<dyn PortalEnrollReceipt>,
) -> PortalEnrollPorts
where
    V: PortalEnrollTokenVerify + 'static,
    R: PortalEnrollHoldingResolve + 'static,
{
    PortalEnrollPorts {
        access: Arc::new(access),
        attempt: Arc::new(attempt),
        account,
        email,
        receipt,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::TimestampMillis;

    struct FixedClock(i64);
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    struct VerifyOk;
    impl PortalEnrollTokenVerify for VerifyOk {
        fn verify<'a>(&'a self, _: &'a str) -> PortalFuture<'a, PortalEnrollClaims> {
            Box::pin(async move {
                Ok(PortalEnrollClaims {
                    slug: "acme".into(),
                    share_id: "share-1".into(),
                })
            })
        }
    }

    struct VerifyEmpty;
    impl PortalEnrollTokenVerify for VerifyEmpty {
        fn verify<'a>(&'a self, _: &'a str) -> PortalFuture<'a, PortalEnrollClaims> {
            Box::pin(async move {
                Ok(PortalEnrollClaims {
                    slug: String::new(),
                    share_id: "share-1".into(),
                })
            })
        }
    }

    struct Fail;
    impl PortalEnrollTokenVerify for Fail {
        fn verify<'a>(&'a self, _: &'a str) -> PortalFuture<'a, PortalEnrollClaims> {
            Box::pin(async move { Err(pool_unavailable()) })
        }
    }

    struct ResolveOk;
    impl PortalEnrollHoldingResolve for ResolveOk {
        fn holding_key<'a>(&'a self, slug: &'a str) -> PortalFuture<'a, String> {
            Box::pin(async move { Ok(format!("holding-{slug}")) })
        }
    }

    struct ResolveFail;
    impl PortalEnrollHoldingResolve for ResolveFail {
        fn holding_key<'a>(&'a self, _: &'a str) -> PortalFuture<'a, String> {
            Box::pin(async move { Err(pool_unavailable()) })
        }
    }

    #[test]
    fn enroll_statements_are_fixed_with_exact_binds() {
        assert_eq!(ENROLL_SHARE_SQL.matches('$').count(), 2);
        assert!(ENROLL_SHARE_SQL.contains("s.user_id IS NULL"));
        assert!(ENROLL_SHARE_SQL.contains("s.expires_at>$2"));
        assert!(ENROLL_SHARE_SQL.contains("legal_destructions"));
        assert_eq!(ENROLLMENT_CONTINUATION_SQL.matches('$').count(), 3);
        assert!(ENROLLMENT_CONTINUATION_SQL.contains("lower(s.email)=$2"));
        assert!(ENROLLMENT_CONTINUATION_SQL.contains("(s.user_id IS NULL OR s.user_id=$3)"));
        assert!(
            ENROLLMENT_CONTINUATION_SQL
                .contains("floor(extract(epoch FROM clock_timestamp())*1000)::bigint")
        );
        assert_eq!(ENROLL_SHARE_RETAINED_SQL.matches('$').count(), 2);
        assert!(!ENROLL_SHARE_RETAINED_SQL.contains("s.user_id IS NULL"));
        assert!(ENROLL_SHARE_RETAINED_SQL.contains("s.expires_at>$2"));
        assert!(ENROLL_SHARE_RETAINED_SQL.contains("legal_destructions"));
        assert!(!ENROLL_SHARE_RETAINED_SQL.contains('?'));
        assert_eq!(ENROLL_ATTEMPT_SQL.matches('$').count(), 4);
        assert!(ENROLL_ATTEMPT_SQL.contains("ON CONFLICT(share_id) DO UPDATE"));
        assert!(ENROLL_ATTEMPT_SQL.contains("RETURNING attempts"));
        for sql in [
            ENROLL_SHARE_SQL,
            ENROLLMENT_CONTINUATION_SQL,
            ENROLL_ATTEMPT_SQL,
        ] {
            assert!(!sql.contains('?'), "positional binds only: {sql}");
        }
    }

    #[test]
    fn purchase_slot_splices_only_validated_predicates() {
        let open = enroll_share_sql(PURCHASE_PREDICATE_OPEN).expect("open");
        assert!(open.contains("WHERE TRUE AND s.id=$1"));
        use super::super::native_r3_legal_portal::{
            PortalPurchaseFragments, portal_purchase_predicate,
        };
        let probe =
            "((EXISTS(SELECT 1 FROM company_package_grants WHERE company_id=i.company_id)))";
        let fragments = PortalPurchaseFragments {
            contracts: probe.into(),
            matters: probe.into(),
            obligations: probe.into(),
            documents: probe.into(),
            access: probe.into(),
            scheduled: "TRUE".into(),
        };
        let predicate = portal_purchase_predicate("i", &fragments).unwrap();
        let enforced = enroll_share_sql(&predicate).expect("enforced");
        assert!(enforced.contains(&format!("WHERE {predicate} AND s.id=$1")));
        let retained = enroll_share_retained_sql(&predicate).expect("retained enforced");
        assert!(retained.contains(&format!("WHERE {predicate} AND s.id=$1")));
        assert!(enroll_share_retained_sql(PURCHASE_PREDICATE_OPEN).is_ok());
        for bad in ["TRUE; DROP TABLE legal_shares", "", "TRUE --"] {
            let error = enroll_share_sql(bad).expect_err("invalid predicate");
            assert_eq!(error.code, "LEGAL_PORTAL_READ_UNAVAILABLE");
            assert_eq!(
                enrollment_continuation_sql(bad).expect_err("invalid").code,
                "LEGAL_PORTAL_READ_UNAVAILABLE"
            );
        }
    }

    #[test]
    fn enroll_owners_reject_an_empty_dispatch_table() {
        let keys = Arc::new(PortalEnrollPoolKeys::new());
        let access = PgPortalEnrollAccess::new(
            Vec::new(),
            Arc::new(VerifyOk),
            Arc::new(ResolveOk),
            Arc::new(FixedClock(7)),
            keys.clone(),
            true,
        );
        assert_eq!(
            access.err().expect("empty dispatch table").code,
            "LEGAL_PORTAL_CONFIG_INVALID"
        );
        let attempt = PgPortalEnrollAttempt::new(Vec::new(), keys);
        assert_eq!(
            attempt.err().expect("empty dispatch table").code,
            "LEGAL_PORTAL_CONFIG_INVALID"
        );
        let recheck = PgPortalEnrollmentRecheck::for_holdings(Vec::new());
        assert_eq!(
            recheck.err().expect("empty dispatch table").code,
            "LEGAL_PORTAL_CONFIG_INVALID"
        );
        let bad_predicate =
            PgPortalEnrollmentRecheck::with_predicate(Vec::new(), "TRUE OR 1=1".into());
        assert_eq!(
            bad_predicate.err().expect("invalid predicate").code,
            "LEGAL_PORTAL_CONFIG_INVALID"
        );
    }

    #[test]
    fn enroll_receipt_statements_are_fixed_with_exact_binds() {
        assert_eq!(ENROLL_RECEIPT_READ_SQL.matches('$').count(), 2);
        assert!(ENROLL_RECEIPT_READ_SQL.contains("FROM command_receipts"));
        assert!(ENROLL_RECEIPT_READ_SQL.contains("command_id=$1 AND operation=$2"));
        assert!(ENROLL_RECEIPT_READ_SQL.contains("FOR UPDATE"));
        assert_eq!(ENROLL_RECEIPT_INSERT_SQL.matches('$').count(), 8);
        assert!(ENROLL_RECEIPT_INSERT_SQL.contains("INSERT INTO command_receipts("));
        assert!(ENROLL_RECEIPT_INSERT_SQL.contains("ON CONFLICT(command_id) DO NOTHING"));
        assert!(!ENROLL_RECEIPT_READ_SQL.contains('?'));
        assert!(!ENROLL_RECEIPT_INSERT_SQL.contains('?'));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(ENROLL_RECEIPT_RESULT).unwrap(),
            serde_json::json!({"enrolled": true})
        );
        assert_eq!(enroll_receipt_id("enroll-key-0001"), "legal-enroll-enroll-key-0001");
    }

    #[test]
    fn enroll_receipt_rejects_an_empty_dispatch_table() {
        let keys = Arc::new(PortalEnrollPoolKeys::new());
        let receipt = PgPortalEnrollReceipt::new(Vec::new(), keys);
        assert_eq!(
            receipt.err().expect("empty dispatch table").code,
            "LEGAL_PORTAL_CONFIG_INVALID"
        );
    }

    async fn lazy_receipt_pool() -> DatabasePool {
        let config = erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_url(
            "postgres://erpx:erpx@127.0.0.1:1/erpx_enroll_receipt_test",
        )
        .expect("config");
        erpx_platform_runtime_server::public::postgres::connect_pool_lazy(
            &config,
            erpx_platform_runtime_server::public::postgres::PoolLimits {
                max_connections: 1,
                acquire_timeout: std::time::Duration::from_millis(100),
            },
        )
        .expect("lazy pool must not connect eagerly")
    }

    #[tokio::test]
    async fn enroll_receipt_fails_closed_without_a_recorded_pool_key() {
        let keys = Arc::new(PortalEnrollPoolKeys::new());
        let receipt = PgPortalEnrollReceipt::new(
            vec![("holding-1".to_owned(), lazy_receipt_pool().await)],
            keys,
        )
        .expect("receipt owner");
        let lookup = receipt
            .lookup("enroll-key-0001", "fingerprint", "share-unknown")
            .await
            .unwrap_err();
        assert_eq!(lookup.code, "LEGAL_PORTAL_READ_UNAVAILABLE");
        assert_eq!(lookup.kind, FailureKind::Unavailable);
        let commit = receipt
            .commit("enroll-key-0001", "fingerprint", "share-unknown", 42)
            .await
            .unwrap_err();
        assert_eq!(commit.code, "LEGAL_PORTAL_READ_UNAVAILABLE");
        assert_eq!(commit.kind, FailureKind::Unavailable);
    }

    #[test]
    fn pool_keys_record_lookup_and_overwrite() {
        let keys = PortalEnrollPoolKeys::new();
        assert_eq!(keys.key_for("share-1"), None);
        keys.record("share-1", "holding-1");
        assert_eq!(keys.key_for("share-1").as_deref(), Some("holding-1"));
        keys.record("share-1", "holding-2");
        assert_eq!(keys.key_for("share-1").as_deref(), Some("holding-2"));
        keys.record("", "holding-1");
        keys.record("share-2", "");
        assert_eq!(keys.key_for("share-2"), None);
    }

    #[tokio::test]
    async fn resolve_invite_maps_every_failure_to_the_retired_404() {
        let ok = resolve_invite(&VerifyOk, &ResolveOk, "token")
            .await
            .expect("ok");
        assert_eq!(ok.0.slug, "acme");
        assert_eq!(ok.1, "holding-acme");
        for error in [
            resolve_invite(&Fail, &ResolveOk, "token")
                .await
                .unwrap_err(),
            resolve_invite(&VerifyEmpty, &ResolveOk, "token")
                .await
                .unwrap_err(),
            resolve_invite(&VerifyOk, &ResolveFail, "token")
                .await
                .unwrap_err(),
        ] {
            assert_eq!(error.code, "LEGAL_INVITATION_UNAVAILABLE");
            assert_eq!(error.kind, FailureKind::NotFound);
            assert_eq!(error.message, "Invitation expired or unavailable.");
        }
    }

    struct RecheckStub(Option<String>);
    impl PortalEnrollmentRecheck for RecheckStub {
        fn recheck<'a>(
            &'a self,
            _: &'a PortalActor,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<String>> {
            let found = self.0.clone();
            Box::pin(async move { Ok(found) })
        }
    }

    #[tokio::test]
    async fn recheck_builds_the_retired_target_or_404s() {
        let actor = PortalActor {
            user_id: "user-1".into(),
            email: "reader@example.test".into(),
            session_id: "session-1".into(),
        };
        let found = RecheckStub(Some("share 1+x".into()));
        let target = portal_enrollment_recheck(&found, &actor, "holding-1", "a b", "share-1")
            .await
            .expect("found");
        assert_eq!(target, "/legal-portal/a%20b?share=share+1%2Bx");
        let missing = RecheckStub(None);
        let error = portal_enrollment_recheck(&missing, &actor, "holding-1", "acme", "gone")
            .await
            .unwrap_err();
        assert_eq!(error.code, "LEGAL_SHARE_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(
            enrollment_recheck_target("acme", "share-1"),
            "/legal-portal/acme?share=share-1"
        );
    }
}
