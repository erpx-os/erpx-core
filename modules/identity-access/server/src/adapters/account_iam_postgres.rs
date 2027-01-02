//! Owner-local composition backend for the Account IAM catch-all
//! router (`account_entry_http::account_iam_router`): the missing
//! concrete `AccountIamBackend` that lets composition mount the router
//! and retire the retained TypeScript catch-all handler (which today
//! forwards to this same native surface through the TS bridge).
//!
//! Every command delegates to the existing owner services instead of
//! new SQL authorities:
//! - `emergency/active|activate|revoke` → `EmergencyAccess`
//!   (the same service behind `recovery_router`), with the
//!   Account-only proof resolved from the presented session exactly
//!   like `recovery_http`.
//! - `mfa/enroll|mfa/verify` passthrough → `AccountSecurity`
//!   enroll/verify, behind the same host-audience resolution, foreign
//!   -Origin refusal, content-type and 8 KiB body bound as
//!   `account_security_http`, returning the native envelope verbatim.
//! - `SecuritySeed` (GET default) → session facts verified on the
//!   Control pool (the join backend's resolver), the
//!   `AccountSecurity` read for `mfaEnabled`, and the lane-45
//!   `PgSessionListRead` projection for `sessions`, reproducing the
//!   retired TS seed `{mfaEnabled, sessions, currentSessionId}`.
//! - `SessionsRevoke {id}` → the retired TS bridge semantics: read
//!   the fresh security seed, fail closed with
//!   `ACCOUNT_SESSION_FAMILY_REQUIRED` unless `id` is a current
//!   family handle, then the scoped family revoke with reason
//!   `Revoke session from account IAM` and the caller's raw
//!   idempotency key; the receipt is exactly `{revoked: true}`.
use crate::adapters::account_entry_http::{
    AccountEntryFuture, AccountIamBackend, AccountIamCommand, AccountIamRequest,
    AccountLaunchBackend, AccountLaunchRequest,
};
use crate::adapters::account_holding_bindings::ConfiguredHoldingRegistry;
use crate::adapters::account_http::{invalid, one_header, presented};
use crate::adapters::account_inbound_http::parse_inbound_account_request;
use crate::adapters::account_sessions::verify_session_in_transaction;
use crate::adapters::native_lane_45::{PgSessionListRead, SessionListRead, SessionRow};
use crate::application::account_ports::DeviceProof;
use crate::application::account_security::AccountSecurity;
use crate::application::recovery::EmergencyAccess;
use crate::domain::account_auth::{AccountPolicy, RequestAudience};
use crate::domain::account_security::RevokeSecurity;
use crate::public::account_contracts::AccountRevision;
use crate::public::account_security_http::{AccountMfaEnrollInput, AccountMfaVerifyInput};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use serde_json::{Value, json};
use std::sync::Arc;

// Parity with `account_http::BODY_LIMIT`, the bound the native MFA
// handlers apply through `json()`.
const MFA_BODY_LIMIT: usize = 8192;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_IAM_UNAVAILABLE",
        "The Account IAM service is unavailable.",
    )
}

fn family_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_SESSION_FAMILY_REQUIRED",
        "Reload Account security and revoke this sign-in there.",
    )
}

fn response_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_ACCOUNT_SECURITY_RESPONSE_INVALID",
        "The Account security response did not match its contract.",
    )
}

/// Session facts behind the seed read: the verified actor's user id
/// and current session id, plus that user's session-list rows.
/// Production resolves both on the Control pool; tests inject fakes.
pub trait IamSessionPort: Send + Sync {
    /// `(user_id, current_session_id)` for the presented Account
    /// session; an absent or foreign session fails closed.
    fn facts<'a>(&'a self, headers: &'a HeaderMap) -> AccountEntryFuture<'a, (String, String)>;
    /// Session rows for one verified user (lane-45 projection).
    fn list<'a>(&'a self, user_id: &'a str) -> AccountEntryFuture<'a, Vec<SessionRow>>;
}

/// Control-pool session port: the join backend's inbound parse plus
/// `verify_session_in_transaction`, and the lane-45 Pg session list.
pub struct PgIamSessionPort {
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    holdings: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
    list: PgSessionListRead,
}

impl PgIamSessionPort {
    pub fn new(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        holdings: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            list: PgSessionListRead::new(control.clone()),
            control,
            policy,
            holdings,
            clock,
        }
    }
}

impl IamSessionPort for PgIamSessionPort {
    fn facts<'a>(&'a self, headers: &'a HeaderMap) -> AccountEntryFuture<'a, (String, String)> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Account) {
                return Err(not_found());
            }
            let proof: DeviceProof = inbound.into_proof();
            let now = self.clock.now().get();
            let environment = self.policy.environment.clone();
            let holdings = self.holdings.clone();
            let session = PgUnitOfWork::new(self.control.clone())
                .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    Box::pin(async move {
                        verify_session_in_transaction(
                            &mut *connection,
                            &proof,
                            &RequestAudience::Account,
                            &environment,
                            now,
                            &holdings,
                        )
                        .await
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })?;
            let session = session.ok_or_else(unauthenticated)?;
            Ok((session.user.id, session.id))
        })
    }

    fn list<'a>(&'a self, user_id: &'a str) -> AccountEntryFuture<'a, Vec<SessionRow>> {
        Box::pin(async move { self.list.list_sessions(user_id).await })
    }
}

fn launch_audience(
    policy: &AccountPolicy,
    host: &str,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    if policy.audience(host) != Some(RequestAudience::Account) {
        return Err(not_found());
    }
    if one_header(headers, "host")? != Some(host) {
        return Err(not_found());
    }
    Ok(())
}

impl AccountLaunchBackend for PgIamSessionPort {
    fn execute<'a>(
        &'a self,
        request: AccountLaunchRequest<'a>,
    ) -> AccountEntryFuture<'a, ()> {
        Box::pin(async move {
            launch_audience(&self.policy, request.host, request.headers)?;
            self.facts(request.headers).await?;
            Ok(())
        })
    }
}

/// Composition backend for `account_iam_router` over the existing
/// `AccountSecurity` and `EmergencyAccess` services (the same
/// instances composition already mounts through
/// `account_security_router` and `recovery_router`) plus the
/// Control-pool session port for the seed read.
pub struct PgAccountIamBackend {
    security: Arc<AccountSecurity>,
    emergency: Arc<EmergencyAccess>,
    sessions: Arc<dyn IamSessionPort>,
}

impl PgAccountIamBackend {
    /// Production wiring: Control session port over `control`.
    pub fn new(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        holdings: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
        security: Arc<AccountSecurity>,
        emergency: Arc<EmergencyAccess>,
    ) -> Self {
        Self::with_sessions(
            security,
            emergency,
            Arc::new(PgIamSessionPort::new(control, policy, holdings, clock)),
        )
    }

    /// Injection constructor (composition tests and owner proofs).
    pub fn with_sessions(
        security: Arc<AccountSecurity>,
        emergency: Arc<EmergencyAccess>,
        sessions: Arc<dyn IamSessionPort>,
    ) -> Self {
        Self {
            security,
            emergency,
            sessions,
        }
    }

    /// Account-audience personal surface guard, mirroring
    /// `account_security_http`'s personal-branch audience refusal.
    fn personal(&self, host: &str) -> Result<(), BusinessError> {
        if self.security.policy.audience(host) != Some(RequestAudience::Account) {
            return Err(not_found());
        }
        Ok(())
    }

    fn emergency_proof(
        &self,
        host: &str,
        headers: &HeaderMap,
    ) -> Result<DeviceProof, BusinessError> {
        let presented = presented(headers, &RequestAudience::Account)?;
        self.emergency.proof(host, &presented)
    }

    /// MFA host-audience and supplied-Origin rules, mirroring
    /// `account_security_http::audience(false, true)`: a missing
    /// Origin is allowed, every supplied foreign Origin is refused.
    fn mfa_audience(
        &self,
        host: &str,
        headers: &HeaderMap,
    ) -> Result<RequestAudience, BusinessError> {
        let audience =
            self.security.policy.audience(host).ok_or_else(|| {
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
            })?;
        if one_header(headers, "origin")?.is_some_and(|origin| origin != format!("https://{host}"))
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the ERPX application to submit this request.",
            ));
        }
        Ok(audience)
    }

    async fn mfa(
        &self,
        host: &str,
        headers: &HeaderMap,
        path: &str,
        body: &[u8],
    ) -> Result<Value, BusinessError> {
        let audience = self.mfa_audience(host, headers)?;
        let presented = presented(headers, &audience)?;
        if path == "mfa/enroll" {
            let _: AccountMfaEnrollInput = mfa_body(headers, body)?;
            let enrollment = self.security.enroll(&presented, audience).await?;
            return Ok(json!({"data": {"secret": enrollment.secret, "uri": enrollment.uri}}));
        }
        if path == "mfa/verify" {
            let input: AccountMfaVerifyInput = mfa_body(headers, body)?;
            let result = self
                .security
                .verify(&presented, audience, input.code)
                .await?;
            return Ok(
                json!({"data": {"verifiedUntil": AccountRevision::new(result.verified_until)?}}),
            );
        }
        Err(not_found())
    }

    async fn seed(&self, host: &str, headers: &HeaderMap) -> Result<Value, BusinessError> {
        self.personal(host)?;
        let (user_id, session_id) = self.sessions.facts(headers).await?;
        let presented = presented(headers, &RequestAudience::Account)?;
        let seed = self.security.read(&presented).await?;
        let rows = self.sessions.list(&user_id).await?;
        Ok(json!({
            "mfaEnabled": seed.mfa_enabled,
            "sessions": rows,
            "currentSessionId": session_id,
        }))
    }

    async fn revoke(
        &self,
        host: &str,
        headers: &HeaderMap,
        id: &str,
    ) -> Result<Value, BusinessError> {
        self.personal(host)?;
        // The personal mutation requires a supplied Origin on the
        // account-security surface; the entry router has already
        // refused a supplied foreign Origin against the target.
        if one_header(headers, "origin")?.is_none() {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use ERPX Account to manage your sign-ins.",
            ));
        }
        let presented = presented(headers, &RequestAudience::Account)?;
        let seed = self.security.read(&presented).await?;
        if !seed.families.iter().any(|family| family.handle == id) {
            return Err(family_required());
        }
        let key = one_header(headers, "idempotency-key")?
            .unwrap_or_default()
            .to_owned();
        let input = RevokeSecurity {
            account_key: seed.account_key,
            expected_revision: seed.revision,
            scope: "family".into(),
            family: Some(id.to_owned()),
            reason: "Revoke session from account IAM".into(),
        };
        let result = self.security.revoke(&presented, input, key).await?;
        if !result.revoked {
            return Err(response_invalid());
        }
        Ok(json!({"revoked": true}))
    }
}

/// The native MFA handlers' `json()` contract over raw bytes:
/// JSON content type first, then the 8 KiB bound, then strict parse.
fn mfa_body<T: serde::de::DeserializeOwned>(
    headers: &HeaderMap,
    body: &[u8],
) -> Result<T, BusinessError> {
    let content = one_header(headers, "content-type")?.unwrap_or_default();
    if content.split(';').next().map(str::trim) != Some("application/json") {
        return Err(invalid("JSON_CONTENT_TYPE_REQUIRED"));
    }
    if body.len() > MFA_BODY_LIMIT {
        return Err(invalid("REQUEST_BODY_TOO_LARGE"));
    }
    serde_json::from_slice(body).map_err(|_| invalid("INVALID_REQUEST_BODY"))
}

impl AccountIamBackend for PgAccountIamBackend {
    fn execute<'a>(&'a self, request: AccountIamRequest<'a>) -> AccountEntryFuture<'a, Value> {
        Box::pin(async move {
            let host = request.host;
            let headers = request.headers;
            match &request.command {
                AccountIamCommand::MfaForward { path, body } => {
                    self.mfa(host, headers, path, body).await
                }
                AccountIamCommand::EmergencyActive => {
                    let proof = self.emergency_proof(host, headers)?;
                    self.emergency.active(proof).await
                }
                AccountIamCommand::EmergencyActivate {
                    input,
                    idempotency_key,
                } => {
                    let proof = self.emergency_proof(host, headers)?;
                    self.emergency.activate(proof, input, idempotency_key).await
                }
                AccountIamCommand::EmergencyRevoke {
                    input,
                    idempotency_key,
                } => {
                    let proof = self.emergency_proof(host, headers)?;
                    self.emergency.revoke(proof, input, idempotency_key).await
                }
                AccountIamCommand::SecuritySeed => self.seed(host, headers).await,
                AccountIamCommand::SessionsRevoke { id } => self.revoke(host, headers, id).await,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::account_auth::HoldingOrigin;
    use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};

    fn policy() -> AccountPolicy {
        AccountPolicy {
            account_origin: "https://account.test".into(),
            account_host: "account.test".into(),
            environment: "development".into(),
            require_email_verification: false,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.test".into(),
                host: "acme.test".into(),
                audience: "holding:development:h001:acme.test".into(),
            }],
            products: Vec::new(),
        }
    }

    fn headers(hosts: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for host in hosts {
            headers.append(
                HeaderName::from_static("host"),
                HeaderValue::from_str(host).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn launch_audience_requires_trusted_account_host() {
        let policy = policy();
        assert!(launch_audience(&policy, "account.test", &headers(&["account.test"])).is_ok());
        for (host, sent) in [
            ("unknown.test", &["unknown.test"][..]),
            ("acme.test", &["acme.test"][..]),
            ("account.test", &["acme.test"][..]),
            ("account.test", &[][..]),
        ] {
            let error = launch_audience(&policy, host, &headers(sent)).unwrap_err();
            assert_eq!(error.kind, FailureKind::NotFound);
            assert_eq!(error.code, "NOT_FOUND");
        }
        let error =
            launch_audience(&policy, "account.test", &headers(&["account.test", "account.test"]))
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "AMBIGUOUS_REQUEST_AUTHORITY");

        let mut non_utf8 = HeaderMap::new();
        non_utf8.append(
            HeaderName::from_static("host"),
            HeaderValue::from_bytes(&[0xff]).unwrap(),
        );
        let error = launch_audience(&policy, "account.test", &non_utf8).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "INVALID_REQUEST_HEADER");
    }
}
