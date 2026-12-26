//! Current Platform Commercial permission retained in the native Holding
//! Account Control unit. No Admin host or business Work actor is invented.
//! Composition retains this Control unit through the Holding's final checks.
use super::account_control_scope::{HoldingAccountControlScope, verify_holding_account_control};
use super::account_holding_bindings::ConfiguredHoldingRegistry;
use crate::{
    application::account_ports::DeviceProof,
    domain::account_auth::{AccountPolicy, RequestAudience},
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use sqlx::{Connection, PgConnection, Row};
use std::sync::Arc;
type Error = PgTransactionError<BusinessError>;

/// Selected request identity only; construction grants no rights.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformCommercialSelection {
    pub user_id: String,
    pub session_id: String,
    pub assignment_id: String,
    pub role: String,
    pub role_revision: i64,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PlatformCommercialOperation {
    Read,
    Apply,
}
pub struct CurrentPlatformCommercialAuthority {
    account: HoldingAccountControlScope,
    selected: PlatformCommercialSelection,
    operation: PlatformCommercialOperation,
    source: String,
    can_manage: bool,
    audience: String,
    environment: String,
}
impl CurrentPlatformCommercialAuthority {
    pub fn selected(&self) -> &PlatformCommercialSelection {
        &self.selected
    }
    pub fn can_manage(&self) -> bool {
        self.can_manage
    }
    pub fn operation(&self) -> PlatformCommercialOperation {
        self.operation
    }
    pub async fn require_current(&self, c: &mut PgConnection, now: i64) -> Result<(), Error> {
        self.account.require_current(c, now).await?;
        let (source, can_manage) = inspect(
            c,
            &self.selected,
            self.operation,
            now,
            &self.audience,
            &self.environment,
        )
        .await?;
        if source != self.source || can_manage != self.can_manage {
            return Err(denied(
                FailureKind::Conflict,
                "PLATFORM_AUTHORITY_CHANGED",
                "Your Platform authority changed. Review again.",
            )
            .into());
        }
        Ok(())
    }
}
fn denied(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}
fn authority() -> BusinessError {
    denied(
        FailureKind::Forbidden,
        "PLATFORM_AUTHORITY_REQUIRED",
        "Your selected Platform assignment is unavailable.",
    )
}

/// Member denials of the TS oracle's `loadIamAuthority` step inside
/// `assertCurrent`, in retained order with its exact texts:
/// suspended member, stale/disabled directory identity, then
/// emergency login without a live elevation. An absent member row
/// (`member_status` `None`) is not a suspension, and a future
/// directory observation is not stale — both mirror TS optional
/// chaining / `observed_at <= now - 300000` exactly.
fn commercial_member_denial(
    member_status: Option<&str>,
    login_policy: Option<&str>,
    directory_enabled: bool,
    connection_active: bool,
    observed_at: i64,
    emergency_live: bool,
    now: i64,
) -> Option<BusinessError> {
    if member_status.is_some_and(|status| status != "active") {
        return Some(denied(
            FailureKind::Forbidden,
            "IDENTITY_SUSPENDED",
            "This identity no longer has access to this company.",
        ));
    }
    if login_policy == Some("directory")
        && (!directory_enabled || !connection_active || observed_at <= now - 300_000)
    {
        return Some(denied(
            FailureKind::Forbidden,
            "DIRECTORY_ACCESS_UNAVAILABLE",
            "Your directory access needs a successful refresh. Contact your administrator.",
        ));
    }
    if login_policy == Some("emergency") && !emergency_live {
        return Some(denied(
            FailureKind::Forbidden,
            "EMERGENCY_ACCESS_REQUIRED",
            "Verify MFA and activate a temporary emergency session in account security.",
        ));
    }
    None
}

/// TS `assertCurrent` session-row conjunction, exactly: both
/// session users are the actor, not revoked, child/parent expiries
/// and the child absolute expiry are strictly after `now`, the
/// parent absolute expiry is not before the child's, authentication
/// is not in the future, the parent absolute expiry is within one
/// session lifetime of authentication, and child/parent
/// authentications are equal. Missing join fields fail closed.
/// The account-control session proof (`read_session` SQL
/// predicates) runs first in the same unit; this recheck mirrors
/// the TS lease's per-call row validation inside `inspect`.
#[allow(clippy::too_many_arguments)]
fn commercial_session_current(
    session_user: Option<&str>,
    parent_user: Option<&str>,
    actor_user_id: &str,
    revoked: bool,
    expires_at: Option<i64>,
    parent_expires_at: Option<i64>,
    absolute_expires_at: Option<i64>,
    parent_absolute_expires_at: Option<i64>,
    authenticated_at: Option<i64>,
    parent_authenticated_at: Option<i64>,
    now: i64,
) -> bool {
    let (
        Some(expires_at),
        Some(parent_expires_at),
        Some(absolute_expires_at),
        Some(parent_absolute_expires_at),
        Some(authenticated_at),
        Some(parent_authenticated_at),
    ) = (
        expires_at,
        parent_expires_at,
        absolute_expires_at,
        parent_absolute_expires_at,
        authenticated_at,
        parent_authenticated_at,
    )
    else {
        return false;
    };
    session_user == Some(actor_user_id)
        && parent_user == Some(actor_user_id)
        && !revoked
        && expires_at > now
        && parent_expires_at > now
        && absolute_expires_at > now
        && parent_absolute_expires_at >= absolute_expires_at
        && authenticated_at <= now
        && parent_absolute_expires_at
            <= authenticated_at + crate::domain::account_auth::SESSION_LIFETIME_MS
        && authenticated_at == parent_authenticated_at
}

/// TS binding step of `withPlatformCommercialAuthority`: the
/// binding read must resolve a parent session for the selected
/// session, else `401 PRODUCT_SESSION_REQUIRED` ("Sign in to
/// Administration through ERPX Account.") — distinct from a
/// revoked/expired session. Runs after source locks and before the
/// account-control session proof, exactly as TS reads the binding
/// before `assertCurrent`. The `verify_current_*` resolver needs
/// no probe: its selection is built from the already-proven
/// account session.
///
/// Deviation from the registered plan text, deliberate: TS binds
/// the plan's hardcoded `audience='admin', environment=
/// 'development'`, while this Rust entry proves sessions under the
/// policy-derived Holding audience/environment (the same binds
/// `read_session` uses). The probe therefore parameterizes
/// audience/environment from the caller policy instead of executing
/// the hardcoded literals — same parent-existence decision, same
/// error, generalized audience contract.
async fn require_commercial_parent_binding(
    c: &mut PgConnection,
    session_id: &str,
    audience: &str,
    environment: &str,
) -> Result<(), Error> {
    let parent: Option<Option<String>> = sqlx::query_scalar(
        "SELECT parent_session_id FROM sso_session_bindings \
         WHERE session_id=$1 AND audience=$2 AND environment=$3",
    )
    .bind(session_id)
    .bind(audience)
    .bind(environment)
    .fetch_optional(&mut *c)
    .await?;
    match parent {
        Some(Some(parent_id)) if !parent_id.is_empty() => Ok(()),
        _ => Err(denied(
            FailureKind::Unauthenticated,
            "PRODUCT_SESSION_REQUIRED",
            "Sign in to Administration through ERPX Account.",
        )
        .into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{commercial_member_denial, commercial_session_current};

    const NOW: i64 = 1_700_000_000_000;

    fn denial(
        status: Option<&str>,
        login: Option<&str>,
        observed: i64,
    ) -> Option<(String, String)> {
        commercial_member_denial(status, login, true, true, observed, true, NOW)
            .map(|error| (error.code.to_string(), error.message.to_string()))
    }

    #[test]
    fn suspended_member_carries_ts_exact_text() {
        assert_eq!(
            denial(Some("suspended"), Some("local"), NOW),
            Some((
                "IDENTITY_SUSPENDED".into(),
                "This identity no longer has access to this company.".into(),
            ))
        );
        // Absent member row is not a suspension.
        assert_eq!(denial(None, None, NOW), None);
        assert_eq!(denial(Some("active"), Some("local"), NOW), None);
    }

    #[test]
    fn directory_stale_or_disabled_carries_ts_exact_text() {
        let stale = Some((
            "DIRECTORY_ACCESS_UNAVAILABLE".to_string(),
            "Your directory access needs a successful refresh. Contact your administrator."
                .to_string(),
        ));
        assert_eq!(
            denial(Some("active"), Some("directory"), NOW - 300_000),
            stale
        );
        assert_eq!(
            denial(Some("active"), Some("directory"), NOW - 60_000),
            None
        );
        // Future observation is not stale in TS (no `observed > now` rule).
        assert_eq!(
            denial(Some("active"), Some("directory"), NOW + 60_000),
            None
        );
        // Disabled identity / inactive connection deny identically.
        assert!(
            commercial_member_denial(
                Some("active"),
                Some("directory"),
                false,
                true,
                NOW,
                true,
                NOW
            )
            .is_some()
        );
        assert!(
            commercial_member_denial(
                Some("active"),
                Some("directory"),
                true,
                false,
                NOW,
                true,
                NOW
            )
            .is_some()
        );
    }

    #[test]
    fn emergency_without_live_elevation_carries_ts_exact_text() {
        assert_eq!(
            commercial_member_denial(
                Some("active"),
                Some("emergency"),
                true,
                true,
                NOW,
                false,
                NOW
            )
            .map(|error| (error.code, error.message)),
            Some((
                "EMERGENCY_ACCESS_REQUIRED",
                "Verify MFA and activate a temporary emergency session in account security.",
            ))
        );
        assert_eq!(
            commercial_member_denial(
                Some("active"),
                Some("emergency"),
                true,
                true,
                NOW,
                true,
                NOW
            ),
            None
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn session_current(
        session_user: Option<&str>,
        parent_user: Option<&str>,
        revoked: bool,
        expires: Option<i64>,
        parent_expires: Option<i64>,
        absolute: Option<i64>,
        parent_absolute: Option<i64>,
        authenticated: Option<i64>,
        parent_authenticated: Option<i64>,
    ) -> bool {
        commercial_session_current(
            session_user,
            parent_user,
            "user-1",
            revoked,
            expires,
            parent_expires,
            absolute,
            parent_absolute,
            authenticated,
            parent_authenticated,
            NOW,
        )
    }

    #[test]
    fn session_row_happy_path_and_each_ts_clause() {
        let life = crate::domain::account_auth::SESSION_LIFETIME_MS;
        let base = (
            Some("user-1"),
            Some("user-1"),
            false,
            Some(NOW + 1_000),
            Some(NOW + 1_000),
            Some(NOW + 1_000),
            Some(NOW + 1_000),
            Some(NOW - 1_000),
            Some(NOW - 1_000),
        );
        let current = |base: (
            Option<&str>,
            Option<&str>,
            bool,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
        )| {
            session_current(
                base.0, base.1, base.2, base.3, base.4, base.5, base.6, base.7, base.8,
            )
        };
        assert!(current(base));
        // Identity equality on both rows.
        assert!(!current((
            Some("other"),
            base.1,
            base.2,
            base.3,
            base.4,
            base.5,
            base.6,
            base.7,
            base.8
        )));
        assert!(!current((
            base.0,
            Some("other"),
            base.2,
            base.3,
            base.4,
            base.5,
            base.6,
            base.7,
            base.8
        )));
        // Revoked.
        assert!(!current((
            base.0, base.1, true, base.3, base.4, base.5, base.6, base.7, base.8
        )));
        // Expiries are strict: equal to now already denies.
        assert!(!current((
            base.0,
            base.1,
            base.2,
            Some(NOW),
            base.4,
            base.5,
            base.6,
            base.7,
            base.8
        )));
        assert!(!current((
            base.0,
            base.1,
            base.2,
            base.3,
            Some(NOW),
            base.5,
            base.6,
            base.7,
            base.8
        )));
        assert!(!current((
            base.0,
            base.1,
            base.2,
            base.3,
            base.4,
            Some(NOW),
            base.6,
            base.7,
            base.8
        )));
        // Parent absolute must not precede child absolute; equal passes.
        assert!(!current((
            base.0,
            base.1,
            base.2,
            base.3,
            base.4,
            base.5,
            Some(NOW + 999),
            base.7,
            base.8
        )));
        assert!(current((
            base.0, base.1, base.2, base.3, base.4, base.5, base.5, base.7, base.8
        )));
        // Authentication in the future denies; equality across rows is required.
        assert!(!current((
            base.0,
            base.1,
            base.2,
            base.3,
            base.4,
            base.5,
            base.6,
            Some(NOW + 1),
            Some(NOW + 1)
        )));
        assert!(!current((
            base.0,
            base.1,
            base.2,
            base.3,
            base.4,
            base.5,
            base.6,
            base.7,
            Some(NOW - 2_000)
        )));
        // Parent absolute beyond one lifetime from authentication denies; at the bound passes.
        let bound = (NOW - 1_000) + life;
        assert!(current((
            base.0,
            base.1,
            base.2,
            Some(bound),
            Some(bound),
            Some(bound),
            Some(bound),
            base.7,
            base.8
        )));
        assert!(!current((
            base.0,
            base.1,
            base.2,
            Some(bound + 1),
            Some(bound + 1),
            Some(bound + 1),
            Some(bound + 1),
            base.7,
            base.8
        )));
        // Missing join fields fail closed.
        assert!(!current((
            None, base.1, base.2, base.3, base.4, base.5, base.6, base.7, base.8
        )));
        assert!(!current((
            base.0, base.1, base.2, None, base.4, base.5, base.6, base.7, base.8
        )));
    }

    #[tokio::test]
    async fn inspect_session_row_current_then_stale_over_postgres() {
        use crate::people_fixture as fixture;
        use erpx_platform_runtime_server::public::postgres::{
            DatabasePool, MigrationTrack, load_migrations, migrate_database,
        };
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            use sqlx::Acquire as _;
            let root =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
            let files = load_migrations(root, MigrationTrack::Control).await.unwrap();
            migrate_database(&pool, MigrationTrack::Control, &files).await.unwrap();
            let now = NOW;
            let seed = |sql: &'static str| {
                let pool = pool.clone();
                async move {
                    sqlx::raw_sql(sql).execute(pool.raw()).await.unwrap();
                }
            };
            seed(
                "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('platform','platform_commercial','Plat',false,1,'active');\
                 INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('platform','platform_commercial',1,'[\"platform.commercial.read\"]','[]','[\"platform\"]','fixture',0);\
                 INSERT INTO iam_members(company_id,user_id,principal_id,status,login_policy,version) VALUES('platform','user-1','principal-1','active','local',1)",
            )
            .await;
            sqlx::raw_sql("INSERT INTO \"user\"(id,name,email,\"createdAt\",\"updatedAt\") VALUES('user-1','Worker','user@example.test',0,0)")
                .execute(pool.raw())
                .await
                .unwrap();
            sqlx::query("INSERT INTO platform_assignments(id,user_id,role,modules_json,valid_from,valid_until) VALUES('a1','user-1','platform_commercial','[]',0,$1)")
                .bind(now + 3_600_000)
                .execute(pool.raw())
                .await
                .unwrap();
            for (id, token) in [("sess-child", "tok-child"), ("sess-parent", "tok-parent")] {
                sqlx::query(
                    "INSERT INTO session(id,token,\"userId\",\"createdAt\",\"updatedAt\",\"expiresAt\") \
                     VALUES($1,$2,'user-1',to_char(to_timestamp($3::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),to_char(to_timestamp($3::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),to_char(to_timestamp($4::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'))",
                )
                .bind(id)
                .bind(token)
                .bind(now - 60_000)
                .bind(now + 3_600_000)
                .execute(pool.raw())
                .await
                .unwrap();
            }
            sqlx::raw_sql(
                "INSERT INTO sso_session_bindings(session_id,audience,environment,parent_session_id,authenticated_at,absolute_expires_at) VALUES \
                 ('sess-child','admin','development','sess-parent',1699999940000,1700003600000),\
                 ('sess-parent','account','development',NULL,1699999940000,1700003600000)",
            )
            .execute(pool.raw())
            .await
            .unwrap();

            let selection = super::PlatformCommercialSelection {
                user_id: "user-1".into(),
                session_id: "sess-child".into(),
                assignment_id: "a1".into(),
                role: "platform_commercial".into(),
                role_revision: 1,
            };
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let (source, can_manage) = super::inspect(
                &mut tx,
                &selection,
                super::PlatformCommercialOperation::Read,
                now,
                "admin",
                "development",
            )
            .await
            .unwrap();
            assert!(!source.is_empty());
            assert!(!can_manage);
            sqlx::query("UPDATE sso_session_bindings SET parent_session_id='sess-child' WHERE session_id='sess-parent' AND audience='account'")
                .execute(&mut *tx)
                .await
                .unwrap();
            let non_root_parent = super::inspect(
                &mut tx,
                &selection,
                super::PlatformCommercialOperation::Read,
                now,
                "admin",
                "development",
            )
            .await
            .unwrap_err();
            match non_root_parent {
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "SESSION_REVOKED");
                    assert_eq!(error.message, "Sign in again to continue.");
                }
                other => panic!("expected business refusal, got {other:?}"),
            }
            sqlx::query("UPDATE sso_session_bindings SET parent_session_id=NULL WHERE session_id='sess-parent' AND audience='account'")
                .execute(&mut *tx)
                .await
                .unwrap();
            let restored = super::inspect(
                &mut tx,
                &selection,
                super::PlatformCommercialOperation::Read,
                now,
                "admin",
                "development",
            )
            .await
            .unwrap();
            assert_eq!(restored.0, source);

            // Expired child session refuses at the session-row check.
            sqlx::query(
                "UPDATE session SET \"expiresAt\"=to_char(to_timestamp($1::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') WHERE id='sess-child'",
            )
            .bind(now - 1_000)
            .execute(&mut *tx)
            .await
            .unwrap();
            // Wrong audience: the binding join filters out, so the
            // session-row check fails closed as revoked.
            let wrong_audience = super::inspect(
                &mut tx,
                &selection,
                super::PlatformCommercialOperation::Read,
                now,
                "holding:other",
                "development",
            )
            .await
            .unwrap_err();
            match wrong_audience {
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "SESSION_REVOKED");
                }
                other => panic!("expected business refusal, got {other:?}"),
            }
            let error = super::inspect(
                &mut tx,
                &selection,
                super::PlatformCommercialOperation::Read,
                now,
                "admin",
                "development",
            )
            .await
            .unwrap_err();
            match error {
                erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "SESSION_REVOKED");
                    assert_eq!(error.message, "Sign in again to continue.");
                }
                other => panic!("expected business refusal, got {other:?}"),
            }
            tx.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn parent_binding_probe_distinguishes_missing_binding_over_postgres() {
        use crate::people_fixture as fixture;
        use erpx_platform_runtime_server::public::postgres::{
            MigrationTrack, PgTransactionError, load_migrations, migrate_database,
        };
        use sqlx::Acquire as _;
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let root =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
            let files = load_migrations(root, MigrationTrack::Control).await.unwrap();
            migrate_database(&pool, MigrationTrack::Control, &files).await.unwrap();
            let now = NOW;
            sqlx::raw_sql(
                "INSERT INTO \"user\"(id,name,email,\"createdAt\",\"updatedAt\") VALUES('user-1','Worker','user@example.test',0,0)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            for id in ["sess-child", "sess-parent"] {
                sqlx::query(
                    "INSERT INTO session(id,token,\"userId\",\"createdAt\",\"updatedAt\",\"expiresAt\") \
                     VALUES($1,$2,'user-1',to_char(to_timestamp($3::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),to_char(to_timestamp($3::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),to_char(to_timestamp($4::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'))",
                )
                .bind(id)
                .bind(format!("tok-{id}"))
                .bind(now - 60_000)
                .bind(now + 3_600_000)
                .execute(pool.raw())
                .await
                .unwrap();
            }
            sqlx::raw_sql(
                "INSERT INTO sso_session_bindings(session_id,audience,environment,parent_session_id,authenticated_at,absolute_expires_at) VALUES \
                 ('sess-child','admin','development','sess-parent',1699999940000,1700003600000),\
                 ('sess-parent','account','development',NULL,1699999940000,1700003600000)",
            )
            .execute(pool.raw())
            .await
            .unwrap();

            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            // Bound child session passes the probe.
            super::require_commercial_parent_binding(
                &mut tx,
                "sess-child",
                "admin",
                "development",
            )
            .await
            .unwrap();
            // Unknown session and the parentless account binding both
            // refuse with the exact TS binding refusal.
            for (session_id, audience) in
                [("sess-unknown", "admin"), ("sess-parent", "account")]
            {
                let error =
                    super::require_commercial_parent_binding(&mut tx, session_id, audience, "development")
                        .await
                        .unwrap_err();
                match error {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.code, "PRODUCT_SESSION_REQUIRED");
                        assert_eq!(
                            error.message,
                            "Sign in to Administration through ERPX Account."
                        );
                    }
                    other => panic!("expected business refusal, got {other:?}"),
                }
            }
            tx.rollback().await.unwrap();
        })
        .await;
    }
}

/// The provider-entry Holding is exact composition configuration, never a
/// request body. READ COMMITTED plus retained source locks prevents borrowing a
/// pre-lock SERIALIZABLE snapshot for current Control authority.
// Fixed platform authority contract; callers supply the full current proof set.
#[allow(clippy::too_many_arguments)]
pub async fn verify_platform_commercial_authority(
    c: &mut PgConnection,
    host: &str,
    proof: DeviceProof,
    policy: AccountPolicy,
    registry: Arc<ConfiguredHoldingRegistry>,
    provider_holding: &HoldingId,
    selected: PlatformCommercialSelection,
    operation: PlatformCommercialOperation,
    now: i64,
) -> Result<CurrentPlatformCommercialAuthority, Error> {
    prepare_sources(c).await?;
    if [
        &selected.user_id,
        &selected.session_id,
        &selected.assignment_id,
        &selected.role,
    ]
    .iter()
    .any(|s| s.is_empty() || s.len() > 128)
        || !(1..=9_007_199_254_740_991).contains(&selected.role_revision)
    {
        return Err(authority().into());
    }
    let holding_audience = match policy.audience(host) {
        Some(RequestAudience::Holding { audience }) => audience,
        _ => String::new(),
    };
    let environment = policy.environment.clone();
    if !holding_audience.is_empty() {
        require_commercial_parent_binding(c, &selected.session_id, &holding_audience, &environment)
            .await?;
    }
    let account = verify_holding_account_control(c, host, proof, policy, registry, now).await?;
    if account.holding_id() != provider_holding
        || account.user_id().as_str() != selected.user_id
        || account.session().id != selected.session_id
    {
        // Selected-vs-proven-account mismatch stays the Rust
        // composition contract (403 authority-required, pinned by
        // the collaboration integration suite); the TS row-user
        // mismatch inside `inspect` is 401 SESSION_REVOKED.
        return Err(authority().into());
    }
    let (source, can_manage) = inspect(
        c,
        &selected,
        operation,
        now,
        &holding_audience,
        &environment,
    )
    .await?;
    Ok(CurrentPlatformCommercialAuthority {
        account,
        selected,
        operation,
        source,
        can_manage,
        audience: holding_audience,
        environment,
    })
}
async fn prepare_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "read committed"
    {
        return Err(PersistenceError::new("PLATFORM_CURRENT_CONTROL_UNIT_REQUIRED").into());
    }
    // Same order as context/family changes; no upgrade after Account reads.
    sqlx::query("LOCK TABLE session IN EXCLUSIVE MODE")
        .execute(&mut *c)
        .await?;
    sqlx::query("LOCK TABLE account_workspace_preferences,admin_provider_contexts,platform_assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,iam_revoked_sessions,iam_emergency_sessions,iam_mfa,iam_mfa_sessions,sso_session_bindings IN SHARE MODE").execute(&mut *c).await?;
    Ok(())
}
/// Resolve the normal per-session provider selection, then the existing
/// assignment cookie hint / saved preference / first current assignment. Hints
/// select an owned current assignment and never supply principal or permission.
// Fixed platform authority contract; callers supply the full current proof set.
#[allow(clippy::too_many_arguments)]
pub async fn verify_current_platform_commercial_authority(
    c: &mut PgConnection,
    host: &str,
    proof: DeviceProof,
    policy: AccountPolicy,
    registry: Arc<ConfiguredHoldingRegistry>,
    provider_holding: &HoldingId,
    assignment_hint: Option<&str>,
    operation: PlatformCommercialOperation,
    now: i64,
) -> Result<CurrentPlatformCommercialAuthority, Error> {
    prepare_sources(c).await?;
    let holding_audience = match policy.audience(host) {
        Some(RequestAudience::Holding { audience }) => audience,
        _ => String::new(),
    };
    let environment = policy.environment.clone();
    let account = verify_holding_account_control(c, host, proof, policy, registry, now).await?;
    if account.holding_id() != provider_holding {
        return Err(authority().into());
    }
    let (selected,saved):(Option<String>,Option<String>)=sqlx::query_as("SELECT (SELECT assignment_id FROM admin_provider_contexts WHERE session_id=$1 AND user_id=$2),(SELECT platform_assignment_id FROM account_workspace_preferences WHERE user_id=$2)")
        .bind(&account.session().id).bind(account.user_id().as_str()).fetch_one(&mut *c).await?;
    let requested = selected.as_deref().or(assignment_hint).or(saved.as_deref());
    let rows=sqlx::query("SELECT CASE WHEN octet_length(a.id)<=128 THEN a.id END id,CASE WHEN octet_length(a.role)<=128 THEN a.role END role,r.published_revision::bigint revision FROM platform_assignments a JOIN iam_roles r ON r.id=a.role AND r.company_id IN('*','platform') AND r.status='active' JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE a.user_id=$1 AND iam_assignment_active(a.id,$2) AND v.scopes_json ? 'platform' ORDER BY a.valid_until,a.id LIMIT 1001")
        .bind(account.user_id().as_str()).bind(now).fetch_all(&mut *c).await?;
    if rows.is_empty() || rows.len() > 1000 {
        return Err(authority().into());
    }
    let mut choices = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    for row in rows {
        let id = row
            .try_get::<Option<String>, _>("id")?
            .ok_or_else(authority)?;
        if !ids.insert(id.clone()) {
            return Err(authority().into());
        }
        choices.push(PlatformCommercialSelection {
            user_id: account.user_id().as_str().into(),
            session_id: account.session().id.clone(),
            assignment_id: id,
            role: row
                .try_get::<Option<String>, _>("role")?
                .ok_or_else(authority)?,
            role_revision: row.try_get("revision")?,
        });
    }
    let choice = requested.and_then(|id| choices.iter().position(|a| a.assignment_id == id));
    // A saved/cookie preference may be stale; the original session provider
    // context is authoritative and must not silently fall back after revocation.
    if selected.is_some() && choice.is_none() {
        return Err(denied(
            FailureKind::Conflict,
            "PROVIDER_CONTEXT_CHANGED",
            "Your selected Platform context changed. Reload and review before continuing.",
        )
        .into());
    }
    let selected = choices.remove(choice.unwrap_or(0));
    let (source, can_manage) = inspect(
        c,
        &selected,
        operation,
        now,
        &holding_audience,
        &environment,
    )
    .await?;
    Ok(CurrentPlatformCommercialAuthority {
        account,
        selected,
        operation,
        source,
        can_manage,
        audience: holding_audience,
        environment,
    })
}
async fn inspect(
    c: &mut PgConnection,
    a: &PlatformCommercialSelection,
    operation: PlatformCommercialOperation,
    now: i64,
    audience: &str,
    environment: &str,
) -> Result<(String, bool), Error> {
    if !(0..=9_007_199_254_740_991).contains(&now) {
        return Err(authority().into());
    }
    let rows=sqlx::query(r#"SELECT a.role,iam_assignment_active(a.id,$4) assignment_active,r.published_revision::bigint role_revision,
      CASE WHEN octet_length(v.permissions_json::text)<=1048576 THEN v.permissions_json END permissions_json,
      CASE WHEN octet_length(v.scopes_json::text)<=65536 THEN v.scopes_json END scopes_json,
      m.status member_status,m.login_policy,COALESCE(i.enabled,false) directory_enabled,COALESCE(i.observed_at,0)::bigint directory_observed_at,COALESCE(c.status='active',false) connection_active,
      selected.user_id selected_user,selected.assignment_id selected_assignment,
      s."userId" session_user,p."userId" parent_user,(EXTRACT(EPOCH FROM s."expiresAt"::timestamptz)*1000)::bigint session_expires_at,(EXTRACT(EPOCH FROM p."expiresAt"::timestamptz)*1000)::bigint parent_expires_at,b.authenticated_at,b.absolute_expires_at,pb.authenticated_at parent_authenticated_at,pb.absolute_expires_at parent_absolute_expires_at,
      EXISTS(SELECT 1 FROM iam_revoked_sessions revoked WHERE revoked.company_id='platform' AND revoked.user_id=$2 AND revoked.session_id IN($1,(SELECT parent_session_id FROM sso_session_bindings WHERE session_id=$1))) revoked,
      EXISTS(SELECT 1 FROM iam_mfa_sessions f JOIN iam_mfa mfa ON mfa.user_id=f.user_id AND mfa.enabled WHERE f.user_id=$2 AND f.session_id=$1 AND f.verified_at>$4-300000 AND f.verified_at<=$4) fresh_mfa,
      EXISTS(SELECT 1 FROM iam_emergency_sessions e WHERE e.company_id='platform' AND e.user_id=$2 AND e.session_id=$1 AND e.expires_at>$4) emergency,
      encode(sha256(convert_to(jsonb_build_array(to_jsonb(a),to_jsonb(r),to_jsonb(v),to_jsonb(m),to_jsonb(i),to_jsonb(c),to_jsonb(selected),to_jsonb(preference))::text,'UTF8')),'hex') source,
      octet_length(v.permissions_json::text)<=1048576 AND octet_length(v.scopes_json::text)<=65536 bounded
      FROM platform_assignments a JOIN iam_roles r ON r.id=a.role AND r.company_id IN('*','platform') AND r.status='active'
      JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision
      LEFT JOIN iam_members m ON m.company_id='platform' AND m.user_id=a.user_id
      LEFT JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id AND i.user_id=m.user_id AND i.connection_id=m.connection_id
      LEFT JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id
      LEFT JOIN admin_provider_contexts selected ON selected.session_id=$1
      LEFT JOIN account_workspace_preferences preference ON preference.user_id=a.user_id
      LEFT JOIN session s ON s.id=$1
      LEFT JOIN sso_session_bindings b ON b.session_id=s.id AND b.audience=$5 AND b.environment=$6
      LEFT JOIN session p ON p.id=b.parent_session_id
      LEFT JOIN sso_session_bindings pb ON pb.session_id=p.id AND pb.audience='account' AND pb.environment=$6 AND pb.parent_session_id IS NULL
      WHERE a.id=$3 AND a.user_id=$2"#).bind(&a.session_id).bind(&a.user_id).bind(&a.assignment_id).bind(now).bind(audience).bind(environment).fetch_all(c).await?;
    if rows.len() != 1 {
        return Err(authority().into());
    }
    let row = &rows[0];
    // TS session-row conjunction first (revoked included), exactly as
    // in `assertCurrent` before the assignment check.
    if !commercial_session_current(
        row.try_get::<Option<String>, _>("session_user")?.as_deref(),
        row.try_get::<Option<String>, _>("parent_user")?.as_deref(),
        &a.user_id,
        row.try_get::<bool, _>("revoked")?,
        row.try_get::<Option<i64>, _>("session_expires_at")?,
        row.try_get::<Option<i64>, _>("parent_expires_at")?,
        row.try_get::<Option<i64>, _>("absolute_expires_at")?,
        row.try_get::<Option<i64>, _>("parent_absolute_expires_at")?,
        row.try_get::<Option<i64>, _>("authenticated_at")?,
        row.try_get::<Option<i64>, _>("parent_authenticated_at")?,
        now,
    ) {
        return Err(denied(
            FailureKind::Unauthenticated,
            "SESSION_REVOKED",
            "Sign in again to continue.",
        )
        .into());
    }
    if !row.try_get::<bool, _>("assignment_active")? || row.try_get::<String, _>("role")? != a.role
    {
        return Err(authority().into());
    }
    if !row.try_get::<bool, _>("bounded")? {
        return Err(denied(
            FailureKind::Unavailable,
            "IAM_AUTHORITY_UNAVAILABLE",
            "Unable to read current authority.",
        )
        .into());
    }
    if row
        .try_get::<Option<String>, _>("selected_user")?
        .is_some_and(|u| u != a.user_id)
        || row
            .try_get::<Option<String>, _>("selected_assignment")?
            .is_some_and(|id| id != a.assignment_id)
    {
        return Err(denied(
            FailureKind::Conflict,
            "PROVIDER_CONTEXT_CHANGED",
            "Your selected Platform context changed. Reload and review before continuing.",
        )
        .into());
    }
    let scopes: Vec<String> =
        serde_json::from_value(row.try_get("scopes_json")?).map_err(|_| authority())?;
    if !scopes.iter().any(|s| s == "platform") {
        return Err(denied(
            FailureKind::Forbidden,
            "PLATFORM_AUTHORITY_REQUIRED",
            "Your selected role is not published for Platform scope.",
        )
        .into());
    }
    if row.try_get::<i64, _>("role_revision")? != a.role_revision {
        return Err(denied(
            FailureKind::Conflict,
            "POLICY_CHANGED",
            "Your Platform policy changed. Refresh and review again.",
        )
        .into());
    }
    let login = row.try_get::<Option<String>, _>("login_policy")?;
    let observed = row.try_get::<i64, _>("directory_observed_at")?;
    if let Some(denial) = commercial_member_denial(
        row.try_get::<Option<String>, _>("member_status")?
            .as_deref(),
        login.as_deref(),
        row.try_get::<bool, _>("directory_enabled")?,
        row.try_get::<bool, _>("connection_active")?,
        observed,
        row.try_get::<bool, _>("emergency")?,
        now,
    ) {
        return Err(denial.into());
    }
    let permissions: Vec<String> =
        serde_json::from_value(row.try_get("permissions_json")?).map_err(|_| authority())?;
    let permissions = crate::domain::effective_authority::effective_authority_permissions(
        &a.role,
        &permissions,
        false,
    );
    let permission = if operation == PlatformCommercialOperation::Apply {
        "platform.commercial.manage"
    } else {
        "platform.commercial.read"
    };
    if !permissions.iter().any(|p| p == permission) {
        return Err(denied(
            FailureKind::Forbidden,
            "PLATFORM_COMMERCIAL_REQUIRED",
            "Your Platform role does not grant this Commercial operation.",
        )
        .into());
    }
    if operation == PlatformCommercialOperation::Apply && !row.try_get::<bool, _>("fresh_mfa")? {
        return Err(denied(
            FailureKind::Forbidden,
            "FRESH_MFA_REQUIRED",
            "Verify an authenticator code before applying a package migration.",
        )
        .into());
    }
    Ok((
        row.try_get("source")?,
        permissions
            .iter()
            .any(|p| p == "platform.commercial.manage"),
    ))
}
