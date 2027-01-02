//! Control-only private session lease. Normal host-specific authentication must
//! establish the supplied proof before this recheck; no business grant is made.
use crate::adapters::portal_session::verify_portal_session;
use crate::domain::{
    account_auth::valid_session_window,
    portal_session::{PortalSessionProof, PortalSessionReadRequest},
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Postgres, Row, Transaction};
type Error = PgTransactionError<BusinessError>;
fn revoked() -> Error {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_REVOKED",
        "Sign in again to open this private document.",
    )
    .into()
}
fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "SESSION_READ_TRANSACTION_REQUIRED",
        "Private reads require the native current-session owner.",
    )
    .into()
}
fn db(error: sqlx::Error) -> Error {
    if matches!(
        error.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("55P03" | "40P01")
    ) {
        BusinessError::new(
            FailureKind::Conflict,
            "SESSION_AUTHORITY_BUSY",
            "Your sign-in is changing. Reload and try again.",
        )
        .into()
    } else {
        error.into()
    }
}
#[derive(Debug)]
struct Binding {
    audience: String,
    environment: String,
    parent: Option<String>,
    authenticated: i64,
    expires: i64,
}
fn timely(authenticated: i64, expires: i64, now: i64) -> bool {
    authenticated > 0 && now > 0 && valid_session_window(authenticated, expires, now)
}
fn proof_timely(bound: bool, authenticated: i64, expires: i64, now: i64) -> bool {
    if bound {
        timely(authenticated, expires, now)
    } else {
        now > 0 && authenticated > 0 && authenticated <= now && expires > now
    }
}
fn fresh(seen: i64, now: i64) -> bool {
    now > 0 && now >= seen
}
fn current(b: &Binding, audience: &str, environment: &str, now: i64) -> bool {
    b.audience == audience
        && b.environment == environment
        && timely(b.authenticated, b.expires, now)
}
async fn binding(
    c: &mut sqlx::PgConnection,
    id: &str,
    lock: bool,
) -> Result<Option<Binding>, Error> {
    let sql = if lock {
        "SELECT audience,environment,parent_session_id,authenticated_at,absolute_expires_at FROM sso_session_bindings WHERE session_id=$1 FOR SHARE"
    } else {
        "SELECT audience,environment,parent_session_id,authenticated_at,absolute_expires_at FROM sso_session_bindings WHERE session_id=$1"
    };
    let row = sqlx::query(sql)
        .bind(id)
        .fetch_optional(c)
        .await
        .map_err(db)?;
    row.map(|r| {
        Ok(Binding {
            audience: r.try_get("audience").map_err(db)?,
            environment: r.try_get("environment").map_err(db)?,
            parent: r.try_get("parent_session_id").map_err(db)?,
            authenticated: r.try_get("authenticated_at").map_err(db)?,
            expires: r.try_get("absolute_expires_at").map_err(db)?,
        })
    })
    .transpose()
}
async fn selected(c: &mut sqlx::PgConnection, id: &str) -> Result<bool, Error> {
    let row:Option<(Option<String>,)>=sqlx::query_as("SELECT b.active_session_id FROM account_device_accounts a JOIN account_device_browsers b ON b.id=a.browser_id WHERE a.session_id=$1").bind(id).fetch_optional(c).await.map_err(db)?;
    Ok(row.is_none_or(|(active,)| active.as_deref() == Some(id)))
}
/// Owns the Control transaction until the caller finishes the Holding unit.
pub struct PortalPrivateSessionLease {
    tx: Transaction<'static, Postgres>,
    expected: PortalSessionProof,
    audience: Option<String>,
    environment: String,
    seen: i64,
}
impl PortalPrivateSessionLease {
    /// Retained development-environment form for recheck-only callers whose
    /// proof was already obtained under the development bindings. Callers
    /// holding a caller-policy environment use [`Self::begin_for_environment`]
    /// (the [`AuthenticatedPortalLease::authenticate`] path does).
    pub async fn begin(
        pool: &DatabasePool,
        expected: PortalSessionProof,
        audience: Option<String>,
        now: i64,
    ) -> Result<Self, Error> {
        Self::begin_for_environment(pool, expected, audience, "development", now).await
    }

    /// `expected` must be the actual normal-authenticated session for this
    /// host, proved under the exact caller-policy `environment`.
    pub async fn begin_for_environment(
        pool: &DatabasePool,
        expected: PortalSessionProof,
        audience: Option<String>,
        environment: &str,
        now: i64,
    ) -> Result<Self, Error> {
        let mut tx = pool.raw().begin().await.map_err(|_| unavailable())?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL READ COMMITTED")
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        sqlx::query("SET LOCAL lock_timeout='5s'")
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        sqlx::query("LOCK TABLE session IN EXCLUSIVE MODE")
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        sqlx::query("LOCK TABLE sso_session_bindings IN SHARE MODE")
            .execute(&mut *tx)
            .await
            .map_err(db)?;
        let mut lease = Self {
            tx,
            expected,
            audience,
            environment: environment.to_owned(),
            seen: now,
        };
        lease.require_current(now).await?;
        Ok(lease)
    }
    /// Recheck while holding the same Control lease; caller supplies fresh time.
    pub async fn require_current(&mut self, now: i64) -> Result<(), Error> {
        if !fresh(self.seen, now)
            || !proof_timely(
                self.audience.is_some(),
                self.expected.authenticated_at,
                self.expected.expires_at,
                now,
            )
        {
            return Err(revoked());
        }
        self.seen = now;
        let c = &mut *self.tx;
        let id = &self.expected.session_id;
        let first = binding(&mut *c, id, false).await?;
        if self.audience.is_none() != first.is_none() {
            return Err(revoked());
        }
        let parent = first.as_ref().and_then(|b| b.parent.clone());
        for row_id in parent.iter().chain(std::iter::once(id)) {
            sqlx::query("SELECT id FROM session WHERE id=$1 FOR SHARE")
                .bind(row_id)
                .fetch_optional(&mut *c)
                .await
                .map_err(db)?;
        }
        let session:Option<(String,i64)>=sqlx::query_as("SELECT \"userId\",(EXTRACT(EPOCH FROM \"expiresAt\"::timestamptz)*1000)::bigint FROM session WHERE id=$1").bind(id).fetch_optional(&mut *c).await.map_err(db)?;
        if !session.is_some_and(|(user, expires)| user == self.expected.user_id && expires > now) {
            return Err(revoked());
        }
        if let Some(audience) = &self.audience {
            let child = binding(&mut *c, id, true).await?.ok_or_else(revoked)?;
            if child.parent != parent || !current(&child, audience, &self.environment, now) {
                return Err(revoked());
            }
            if audience == "account" {
                if parent.is_some() || !selected(&mut *c, id).await? {
                    return Err(revoked());
                }
            } else {
                let parent_id = parent.as_deref().ok_or_else(revoked)?;
                let pb = binding(&mut *c, parent_id, true)
                    .await?
                    .ok_or_else(revoked)?;
                let ps:Option<(String,i64)>=sqlx::query_as("SELECT \"userId\",(EXTRACT(EPOCH FROM \"expiresAt\"::timestamptz)*1000)::bigint FROM session WHERE id=$1").bind(parent_id).fetch_optional(&mut *c).await.map_err(db)?;
                if pb.parent.is_some()
                    || !current(&pb, "account", &self.environment, now)
                    || pb.authenticated != child.authenticated
                    || pb.expires < child.expires
                    || !ps.is_some_and(|(u, e)| u == self.expected.user_id && e > now)
                    || !selected(&mut *c, parent_id).await?
                {
                    return Err(revoked());
                }
            }
        }
        let user: Option<(String, i64)> =
            sqlx::query_as("SELECT email,\"emailVerified\" FROM \"user\" WHERE id=$1")
                .bind(&self.expected.user_id)
                .fetch_optional(c)
                .await
                .map_err(db)?;
        if !user.is_some_and(|(email, verified)| {
            verified != 0 && email.to_lowercase() == self.expected.email.to_lowercase()
        }) {
            return Err(revoked());
        }
        Ok(())
    }
    pub async fn commit(self) -> Result<(), Error> {
        self.tx.commit().await.map_err(db)
    }
    pub async fn rollback(self) -> Result<(), Error> {
        self.tx.rollback().await.map_err(db)
    }
}

/// Token-authenticated lease. Unlike the recheck-only lease, its constructor
/// itself verifies the presented token through the Identity owner.
pub struct AuthenticatedPortalLease {
    lease: PortalPrivateSessionLease,
}

/// A current identity borrowed from the live authenticated lease. Private
/// fields prevent callers from constructing a view from arbitrary user facts.
pub struct VerifiedPortalIdentity<'a> {
    proof: &'a PortalSessionProof,
}
impl VerifiedPortalIdentity<'_> {
    pub fn session_id(&self) -> &str {
        &self.proof.session_id
    }
    pub fn user_id(&self) -> &str {
        &self.proof.user_id
    }
    pub fn email(&self) -> &str {
        &self.proof.email
    }
    pub fn email_verified(&self) -> bool {
        self.proof.email_verified
    }
    pub fn authenticated_at(&self) -> i64 {
        self.proof.authenticated_at
    }
    pub fn expires_at(&self) -> i64 {
        self.proof.expires_at
    }
}
impl AuthenticatedPortalLease {
    /// Verify the opaque token before acquiring the Control fence, matching the
    /// normal-auth-before-lease ordering. Never retains the token.
    pub async fn authenticate(
        pool: &DatabasePool,
        request: &PortalSessionReadRequest<'_>,
        now: i64,
    ) -> Result<Self, Error> {
        let mut c = pool.raw().acquire().await.map_err(|_| unavailable())?;
        let proof = verify_portal_session(&mut c, request, now)
            .await?
            .ok_or_else(revoked)?;
        drop(c);
        let lease = PortalPrivateSessionLease::begin_for_environment(
            pool,
            proof,
            request.audience.map(str::to_owned),
            request.environment,
            now,
        )
        .await?;
        Ok(Self { lease })
    }
    /// The borrowed view cannot outlive the held lease or overlap its mutation.
    pub async fn verified_identity(
        &mut self,
        now: i64,
    ) -> Result<VerifiedPortalIdentity<'_>, Error> {
        self.lease.require_current(now).await?;
        Ok(VerifiedPortalIdentity {
            proof: &self.lease.expected,
        })
    }
    pub async fn require_current(&mut self, now: i64) -> Result<(), Error> {
        self.lease.require_current(now).await
    }
    pub async fn commit(self) -> Result<(), Error> {
        self.lease.commit().await
    }
    pub async fn rollback(self) -> Result<(), Error> {
        self.lease.rollback().await
    }
}

#[cfg(test)]
mod tests {
    use super::{Binding, current, fresh, proof_timely, timely};

    const NOW: i64 = 1_800_000_000_000;

    fn binding(audience: &str, environment: &str) -> Binding {
        Binding {
            audience: audience.to_owned(),
            environment: environment.to_owned(),
            parent: None,
            authenticated: NOW - 1_000,
            expires: NOW + 1_000,
        }
    }

    #[test]
    fn current_binds_caller_environment_not_development_literal() {
        let staging = binding("portal", "staging");
        assert!(current(&staging, "portal", "staging", NOW));
        assert!(!current(&staging, "portal", "development", NOW));
        assert!(!current(&staging, "account", "staging", NOW));
        let development = binding("account", "development");
        assert!(current(&development, "account", "development", NOW));
        assert!(!current(&development, "account", "staging", NOW));
    }

    #[test]
    fn current_keeps_expiry_window_rules() {
        let expired = Binding {
            expires: NOW,
            ..binding("portal", "staging")
        };
        assert!(!current(&expired, "portal", "staging", NOW));
        let future_auth = Binding {
            authenticated: NOW + 1,
            ..binding("portal", "staging")
        };
        assert!(!current(&future_auth, "portal", "staging", NOW));
    }

    #[test]
    fn timely_rejects_missing_time_and_exact_expiry() {
        assert!(!timely(NOW - 1_000, NOW + 1_000, 0));
        assert!(!timely(NOW - 1_000, NOW + 1_000, -1));
        assert!(!timely(0, NOW + 1_000, NOW));
        assert!(!timely(NOW - 1_000, NOW, NOW));
        assert!(timely(NOW - 1_000, NOW + 1_000, NOW));
    }

    #[test]
    fn proof_timely_caps_only_bound_proofs() {
        let long_auth = NOW - 379 * 24 * 60 * 60 * 1000;
        assert!(proof_timely(false, long_auth, NOW + 1_000, NOW));
        assert!(!proof_timely(true, long_auth, NOW + 1_000, NOW));
        assert!(proof_timely(true, NOW - 1_000, NOW + 1_000, NOW));
        assert!(!proof_timely(false, 0, NOW + 1_000, NOW));
        assert!(!proof_timely(false, NOW + 1, NOW + 1_000, NOW));
        assert!(!proof_timely(false, NOW - 1_000, NOW, NOW));
        assert!(!proof_timely(false, NOW - 1_000, NOW + 1_000, 0));
    }

    #[test]
    fn fresh_rejects_clock_rollback() {
        assert!(fresh(NOW, NOW));
        assert!(fresh(NOW, NOW + 1));
        assert!(!fresh(NOW, NOW - 1));
        assert!(!fresh(0, 0));
    }
}
