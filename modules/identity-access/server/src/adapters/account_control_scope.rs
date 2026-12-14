//! Current Holding Account proof lent to Control owners. It carries no Company,
//! role or business permission; preference values cannot mint any such authority.
use super::{
    account_holding_bindings::{ConfiguredHoldingRegistry, CurrentHoldingBinding},
    account_sessions::verify_session_in_transaction,
};
use crate::{
    application::account_ports::DeviceProof,
    domain::account_auth::{AccountPolicy, AccountSession, RequestAudience},
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId, UserId};
use sqlx::{Connection, PgConnection};
use std::sync::Arc;
type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);
async fn unit(c: &mut PgConnection) -> Result<Unit, Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("ACCOUNT_CONTROL_UNIT_REQUIRED").into());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_REVOKED",
        "Sign in again to continue.",
    )
    .into()
}
/// Retained TS (`public/account-preferences.ts`): `ApiError(404, "NOT_FOUND",
/// "Not found.")`. Only a Holding audience may mint this Control scope.
fn holding_audience(audience: Option<RequestAudience>) -> Result<RequestAudience, Error> {
    audience
        .filter(|a| matches!(a, RequestAudience::Holding { .. }))
        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.").into())
}
/// The bounded (8192-byte) presentation read yields `None` when oversize/missing.
fn holding_presentation_name(name: Option<String>) -> Result<String, Error> {
    name.ok_or_else(|| {
        BusinessError::new(
            FailureKind::Unavailable,
            "ACCOUNT_BINDING_UNAVAILABLE",
            "The Holding presentation is unavailable.",
        )
        .into()
    })
}
/// Drift inside the retained unit (rename, oversize, missing row) revokes as `changed`.
fn require_name_current(current: Option<&str>, retained: &str) -> Result<(), Error> {
    if current == Some(retained) {
        Ok(())
    } else {
        Err(changed())
    }
}
pub struct HoldingAccountControlScope {
    unit: Unit,
    session: AccountSession,
    user_id: UserId,
    audience: RequestAudience,
    proof: DeviceProof,
    policy: AccountPolicy,
    registry: Arc<ConfiguredHoldingRegistry>,
    binding: CurrentHoldingBinding,
    holding_slug: String,
    holding_name: String,
}
impl HoldingAccountControlScope {
    pub fn session(&self) -> &AccountSession {
        &self.session
    }
    pub fn user_id(&self) -> &UserId {
        &self.user_id
    }
    pub fn holding_id(&self) -> &HoldingId {
        self.binding.holding_id()
    }
    pub fn holding_slug(&self) -> &str {
        &self.holding_slug
    }
    pub fn holding_name(&self) -> &str {
        &self.holding_name
    }
    pub async fn require_current(&self, c: &mut PgConnection, now: i64) -> Result<(), Error> {
        if unit(c).await? != self.unit {
            return Err(changed());
        }
        let current = verify_session_in_transaction(
            c,
            &self.proof,
            &self.audience,
            &self.policy.environment,
            now,
            &self.registry,
        )
        .await?
        .ok_or_else(changed)?;
        if current != self.session {
            return Err(changed());
        }
        self.binding.require_current(c).await?;
        let name: Option<Option<String>> = sqlx::query_scalar(
            "SELECT CASE WHEN octet_length(display_name)<=8192 THEN display_name END FROM holding_bindings WHERE holding_id=$1 FOR SHARE",
        )
        .bind(self.holding_id().as_str())
        .fetch_optional(&mut *c)
        .await?;
        require_name_current(name.as_ref().and_then(|n| n.as_deref()), &self.holding_name)?;
        Ok(())
    }
}
pub async fn verify_holding_account_control(
    c: &mut PgConnection,
    host: &str,
    proof: DeviceProof,
    policy: AccountPolicy,
    registry: Arc<ConfiguredHoldingRegistry>,
    now: i64,
) -> Result<HoldingAccountControlScope, Error> {
    policy.validate()?;
    let audience = holding_audience(policy.audience(host))?;
    let configured = registry.expected_for_audience(&audience)?;
    let holding_slug = configured.slug.clone();
    let session =
        verify_session_in_transaction(c, &proof, &audience, &policy.environment, now, &registry)
            .await?
            .ok_or_else(changed)?;
    let binding = registry.read_current(c, &audience).await?;
    let holding_name:Option<String>=sqlx::query_scalar("SELECT CASE WHEN octet_length(display_name)<=8192 THEN display_name END FROM holding_bindings WHERE holding_id=$1 FOR SHARE").bind(binding.holding_id().as_str()).fetch_one(&mut *c).await?;
    let holding_name = holding_presentation_name(holding_name)?;
    let scope = HoldingAccountControlScope {
        unit: unit(c).await?,
        user_id: UserId::new(session.user.id.clone())?,
        session,
        audience,
        proof,
        policy,
        registry,
        binding,
        holding_slug,
        holding_name,
    };
    scope.require_current(c, now).await?;
    Ok(scope)
}
#[cfg(test)]
mod tests {
    use super::*;
    /// TS oracle refusal (`platform-commercial-authority-oracle.ts`:
    /// `ApiError(401, "SESSION_REVOKED", "Sign in again to continue.")`),
    /// also pinned through the consumer in `platform_commercial_authority`.
    #[test]
    fn changed_is_exact_ts_session_revoked_refusal() {
        let PgTransactionError::Business(error) = changed() else {
            panic!("changed must be a business refusal");
        };
        assert_eq!(
            (error.kind, error.code, error.message),
            (
                FailureKind::Unauthenticated,
                "SESSION_REVOKED",
                "Sign in again to continue."
            )
        );
    }

    fn business(error: Error) -> (FailureKind, &'static str, &'static str) {
        let PgTransactionError::Business(error) = error else {
            panic!("refusal must be a business refusal");
        };
        (error.kind, error.code, error.message)
    }

    #[test]
    fn non_holding_audience_is_exact_ts_not_found() {
        // Retained TS (`public/account-preferences.ts`):
        // `ApiError(404, "NOT_FOUND", "Not found.")`.
        for audience in [None, Some(RequestAudience::Account)] {
            assert_eq!(
                business(holding_audience(audience).unwrap_err()),
                (FailureKind::NotFound, "NOT_FOUND", "Not found.")
            );
        }
        assert_eq!(
            holding_audience(Some(RequestAudience::Holding {
                audience: "holding:development:h001:acme".into(),
            }))
            .unwrap(),
            RequestAudience::Holding {
                audience: "holding:development:h001:acme".into(),
            }
        );
    }

    #[test]
    fn oversize_or_missing_presentation_name_is_unavailable() {
        assert_eq!(
            business(holding_presentation_name(None).unwrap_err()),
            (
                FailureKind::Unavailable,
                "ACCOUNT_BINDING_UNAVAILABLE",
                "The Holding presentation is unavailable."
            )
        );
        assert_eq!(
            holding_presentation_name(Some("Acme".into())).unwrap(),
            "Acme"
        );
    }

    #[test]
    fn name_drift_on_recheck_is_exact_ts_session_revoked() {
        assert!(require_name_current(Some("Acme"), "Acme").is_ok());
        // Oversize (the bounded re-read yields `None`), rename, and a
        // missing row are all drift inside the retained unit.
        for current in [None, Some("Other"), Some("")] {
            assert_eq!(
                business(require_name_current(current, "Acme").unwrap_err()),
                (
                    FailureKind::Unauthenticated,
                    "SESSION_REVOKED",
                    "Sign in again to continue."
                )
            );
        }
    }
}
