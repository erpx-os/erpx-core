//! Composition transaction boundary for the native Platform
//! `assignments/active` owner. Mirrors `provider_context_http.rs`:
//! session verification, the `erpx` company hint and the
//! Holding/Control transaction boundaries live here; every business
//! rule stays in the identity-access owner cores.

use erpx_identity_access_server::public::{
    AccountPolicy, AccountSession, DeviceProof, RequestAudience,
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_inbound_http::parse_inbound_account_request,
    account_sessions::verify_session_in_transaction,
    erpx_manage_authority::{ManageErpxRequest, ManageHeaders},
    platform_assignments_active::{
        PlatformAssignmentsActivePort, PlatformSelectFuture, PlatformSelectInput,
        PlatformSelectRequest, PlatformSelectedFuture, read_platform_assignment_selected,
        select_platform_assignment,
    },
    work_context::HoldingWorkContextInspector,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, header};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, TimestampMillis};
use std::sync::Arc;

struct SharedClock(Arc<dyn Clock + Send + Sync>);
impl Clock for SharedClock {
    fn now(&self) -> TimestampMillis {
        self.0.now()
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "PLATFORM_ASSIGNMENTS_ACTIVE_PERSISTENCE",
            "The Platform role could not be read or selected.",
        ),
    }
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn sign_in_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SIGN_IN_REQUIRED",
        "Sign in to Administration.",
    )
}

fn session_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "ACCOUNT_SESSION_UNAVAILABLE",
            "The Account session is unavailable.",
        ),
    }
}

fn header_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|part| {
            let (cookie_name, value) = part.trim().split_once('=')?;
            (cookie_name == name && !value.is_empty() && value.len() <= 128)
                .then(|| value.to_owned())
        })
}

fn manage_headers(headers: &HeaderMap) -> ManageHeaders {
    ManageHeaders {
        method: Some(
            header_value(headers, "x-erpx-method")
                .or_else(|| header_value(headers, "x-erpx-request-method"))
                .unwrap_or_else(|| "POST".to_owned()),
        ),
        has_context_revision: headers.contains_key("x-erpx-context-revision"),
        platform_assignment: header_value(headers, "x-erpx-platform-assignment"),
    }
}

fn explicit_company(headers: &HeaderMap) -> Option<String> {
    header_value(headers, "x-erpx-requested-company")
        .or_else(|| header_value(headers, "x-erpx-context-company"))
        .or_else(|| cookie_value(headers, "erpx_company_h003"))
}

pub struct PlatformAssignmentsActiveBackend {
    policy: Arc<AccountPolicy>,
    holdings: Arc<ConfiguredHoldingRegistry>,
    control: DatabasePool,
    holding: DatabasePool,
    inspector: Arc<HoldingWorkContextInspector>,
    preferences: crate::native_account_preferences::NativeAccountPreferenceService<SharedClock>,
    clock: Arc<dyn Clock + Send + Sync>,
    is_admin_host: bool,
}

impl PlatformAssignmentsActiveBackend {
    pub fn new(
        policy: Arc<AccountPolicy>,
        holdings: Arc<ConfiguredHoldingRegistry>,
        control: DatabasePool,
        holding: DatabasePool,
        inspector: Arc<HoldingWorkContextInspector>,
        clock: Arc<dyn Clock + Send + Sync>,
        is_admin_host: bool,
    ) -> Self {
        let preferences = crate::native_account_preferences::NativeAccountPreferenceService {
            control: control.clone(),
            inspector: inspector.clone(),
            policy: policy.clone(),
            registry: holdings.clone(),
            clock: Arc::new(SharedClock(clock.clone())),
        };
        Self {
            policy,
            holdings,
            control,
            holding,
            inspector,
            preferences,
            clock,
            is_admin_host,
        }
    }

    async fn session(
        &self,
        headers: &HeaderMap,
    ) -> Result<(AccountSession, String, DeviceProof, String), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        let audience = match inbound.audience() {
            RequestAudience::Holding { audience } => audience.clone(),
            RequestAudience::Account => return Err(not_found()),
        };
        let proof: DeviceProof = inbound.into_proof();
        let host = header_value(headers, "host").unwrap_or_default();
        let proof_for_verify = proof.clone();
        let now = self.clock.now().get();
        let environment = self.policy.environment.clone();
        let holdings = self.holdings.clone();
        let requested = RequestAudience::Holding {
            audience: audience.clone(),
        };
        let session = PgUnitOfWork::new(self.control.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    verify_session_in_transaction(
                        &mut *connection,
                        &proof_for_verify,
                        &requested,
                        &environment,
                        now,
                        &holdings,
                    )
                    .await
                })
            })
            .await
            .map_err(session_business)?
            .ok_or_else(sign_in_required)?;
        Ok((session, audience, proof, host))
    }

    async fn company_id(
        &self,
        headers: &HeaderMap,
        host: &str,
        proof: DeviceProof,
    ) -> Result<String, BusinessError> {
        if let Some(front) =
            header_value(headers, "x-erpx-front-company").filter(|value| !value.is_empty())
        {
            let companies = crate::native_work_roles::companies(
                &self.inspector,
                host,
                proof,
                Arc::new(SharedClock(self.clock.clone())),
            )
            .await
            .map_err(business)?;
            return Ok(companies
                .companies
                .iter()
                .find(|company| company.slug == front || company.id == front)
                .map(|company| company.id.clone())
                .unwrap_or_default());
        }
        if let Some(explicit) = explicit_company(headers) {
            return Ok(explicit);
        }
        let preferences = self
            .preferences
            .read(host.to_owned(), proof.clone())
            .await
            .map_err(business)?;
        if let Some(company) = preferences.company {
            return Ok(company.company_id);
        }
        let companies = crate::native_work_roles::companies(
            &self.inspector,
            host,
            proof,
            Arc::new(SharedClock(self.clock.clone())),
        )
        .await
        .map_err(business)?;
        Ok(if companies.companies.len() == 1 {
            companies.companies[0].id.clone()
        } else {
            String::new()
        })
    }
}

impl PlatformAssignmentsActivePort for PlatformAssignmentsActiveBackend {
    fn read_selected<'a>(&'a self, headers: &'a HeaderMap) -> PlatformSelectedFuture<'a> {
        Box::pin(async move {
            let (session, _audience, _proof, _host) = self.session(headers).await?;
            let cookie = cookie_value(headers, "erpx_assignment_platform");
            let now = self.clock.now().get();
            let user_id = session.user.id;
            let session_id = session.id;
            let is_admin_host = self.is_admin_host;
            PgUnitOfWork::new(self.control.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let user_id = user_id.clone();
                    let session_id = session_id.clone();
                    let cookie = cookie.clone();
                    Box::pin(async move {
                        read_platform_assignment_selected(
                            &mut *connection,
                            &user_id,
                            &session_id,
                            is_admin_host,
                            cookie.as_deref(),
                            now,
                        )
                        .await
                        .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn select<'a>(
        &'a self,
        headers: &'a HeaderMap,
        body: Vec<u8>,
        origin: Option<String>,
        expected_origin: &str,
    ) -> PlatformSelectFuture<'a> {
        let expected_origin = expected_origin.to_owned();
        Box::pin(async move {
            let (session, audience, proof, host) = self.session(headers).await?;
            let company_id = self.company_id(headers, &host, proof).await?;
            let manage = ManageErpxRequest {
                user_id: session.user.id.clone(),
                session_id: session.id.clone(),
                session_expires_at: session.expires_at,
                company_id,
                headers: manage_headers(headers),
                is_admin_host: self.is_admin_host,
                selected_cookie: cookie_value(headers, "erpx_assignment_platform"),
            };
            let input = PlatformSelectInput {
                manage,
                audience: Some(audience),
            };
            let key = uuid::Uuid::new_v4().to_string();
            let now = self.clock.now().get();
            let expected_origin = expected_origin.to_owned();
            let holding_pool = self.holding.clone();
            PgUnitOfWork::new(self.control.clone())
                .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |control| {
                    let holding_pool = holding_pool.clone();
                    let input = input.clone();
                    let body = body.clone();
                    let origin = origin.clone();
                    let expected_origin = expected_origin.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        PgUnitOfWork::new(holding_pool)
                            .run_with_context::<_, BusinessError, _, _>(
                                TransactionOptions::default(),
                                control,
                                move |holding, control| {
                                    let input = input.clone();
                                    let body = body.clone();
                                    let origin = origin.clone();
                                    let expected_origin = expected_origin.clone();
                                    let key = key.clone();
                                    Box::pin(async move {
                                        select_platform_assignment(
                                            control,
                                            &mut *holding,
                                            &input,
                                            PlatformSelectRequest {
                                                body: &body,
                                                origin: origin.as_deref(),
                                                expected_origin: &expected_origin,
                                                idempotency_key: &key,
                                                now,
                                            },
                                        )
                                        .await
                                        .map_err(PgTransactionError::Business)
                                    })
                                },
                            )
                            .await
                    })
                })
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(*name, HeaderValue::from_str(value).expect("valid header value"));
        }
        headers
    }

    #[test]
    fn manage_headers_defaults_to_actual_post_method() {
        let parsed = manage_headers(&headers(&[]));
        assert_eq!(parsed.method.as_deref(), Some("POST"));
        assert!(!parsed.has_context_revision);
        assert_eq!(parsed.platform_assignment, None);
    }

    #[test]
    fn manage_headers_prefers_x_erpx_method_then_request_method() {
        let parsed = manage_headers(&headers(&[
            ("x-erpx-method", "PUT"),
            ("x-erpx-request-method", "DELETE"),
            ("x-erpx-context-revision", "r1"),
            ("x-erpx-platform-assignment", "pa1"),
        ]));
        assert_eq!(parsed.method.as_deref(), Some("PUT"));
        assert!(parsed.has_context_revision);
        assert_eq!(parsed.platform_assignment.as_deref(), Some("pa1"));
        let fallback = manage_headers(&headers(&[("x-erpx-request-method", "PATCH")]));
        assert_eq!(fallback.method.as_deref(), Some("PATCH"));
    }

    #[test]
    fn explicit_company_precedence_is_requested_then_context_then_cookie() {
        assert_eq!(
            explicit_company(&headers(&[
                ("x-erpx-requested-company", "req"),
                ("x-erpx-context-company", "ctx"),
                ("cookie", "erpx_company_h003=cook"),
            ]))
            .as_deref(),
            Some("req")
        );
        assert_eq!(
            explicit_company(&headers(&[
                ("x-erpx-context-company", "ctx"),
                ("cookie", "erpx_company_h003=cook"),
            ]))
            .as_deref(),
            Some("ctx")
        );
        assert_eq!(
            explicit_company(&headers(&[("cookie", "erpx_company_h003=cook")])).as_deref(),
            Some("cook")
        );
        assert_eq!(explicit_company(&headers(&[])), None);
    }

    #[test]
    fn cookie_value_ignores_empty_and_overlong_values() {
        assert_eq!(
            cookie_value(
                &headers(&[("cookie", "erpx_company_h003=")]),
                "erpx_company_h003"
            ),
            None
        );
        let long = "x".repeat(129);
        let header = format!("erpx_company_h003={long}");
        assert_eq!(
            cookie_value(&headers(&[("cookie", &header)]), "erpx_company_h003"),
            None
        );
        let exact = "x".repeat(128);
        let header = format!("erpx_company_h003={exact}");
        assert_eq!(
            cookie_value(&headers(&[("cookie", &header)]), "erpx_company_h003").as_deref(),
            Some(exact.as_str())
        );
    }
}
