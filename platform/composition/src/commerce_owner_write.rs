//! Composition for the native Commerce owner-write command HTTP route.
use erpx_commerce_server::public::owner_write::{OwnerWriteActor, PgOwnerWrite, execute_owner_write};
use erpx_commerce_server::public::owner_write_http::{
    DenyOwnerWriteSession, OwnerWriteBackend, OwnerWriteFuture, OwnerWriteRequest,
    OwnerWriteResponse, OwnerWriteSessionPort, OwnerWriteTarget, commerce_owner_write_router,
    commerce_owner_write_router_with_session,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "COMMERCE_OWNER_WRITE_SESSION_REQUIRED",
        "Use a current Commerce work session.",
    )
}

fn required_header(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let value = values
        .next()
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .map(str::to_owned);
    if values.next().is_some() {
        return Err(session_required());
    }
    value.ok_or_else(session_required)
}

pub struct DevelopmentCommerceOwnerWriteSessionPort;

impl OwnerWriteSessionPort for DevelopmentCommerceOwnerWriteSessionPort {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> erpx_commerce_server::public::owner_write_http::OwnerWriteActorFuture<'a> {
        Box::pin(async move {
            let company = required_header(headers, CONTEXT_COMPANY)?;
            if host.is_empty() && !holding_slug.is_empty() && holding_slug != company {
                return Err(session_required());
            }
            let user = required_header(headers, CONTEXT_USER)?;
            Ok(OwnerWriteActor::new(&user, &company, true))
        })
    }
}

pub fn commerce_owner_write_session(
    test_or_development: bool,
) -> Arc<dyn OwnerWriteSessionPort> {
    if test_or_development {
        Arc::new(DevelopmentCommerceOwnerWriteSessionPort)
    } else {
        Arc::new(DenyOwnerWriteSession)
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_OWNER_WRITE_UNAVAILABLE",
        "The native Commerce service is unavailable.",
    )
}
fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct CommerceOwnerWriteBackend<C> {
    holding: DatabasePool,
    clock: Arc<C>,
}
impl<C: Clock + Send + Sync + 'static> CommerceOwnerWriteBackend<C> {
    pub fn new(holding: DatabasePool, clock: Arc<C>) -> Self {
        Self { holding, clock }
    }
    fn caller(headers: &HeaderMap) -> Result<String, BusinessError> {
        let mut values = headers.get_all(CONTEXT_USER).iter();
        let first = values.next();
        if values.next().is_some() {
            return Err(BusinessError::invalid(
                "COMMERCE_OWNER_WRITE_REQUEST_INVALID",
                "Use one bounded command.",
            ));
        }
        first
            .and_then(|v| v.to_str().ok())
            .filter(|v| !v.is_empty() && v.len() <= 200)
            .map(str::to_owned)
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unauthenticated,
                    "SIGN_IN_REQUIRED",
                    "Sign in to change Commerce data.",
                )
            })
    }
}
impl<C: Clock + Send + Sync + 'static> OwnerWriteBackend for CommerceOwnerWriteBackend<C> {
    fn write<'a>(
        &'a self,
        request: OwnerWriteRequest<'a>,
    ) -> OwnerWriteFuture<'a, OwnerWriteResponse> {
        Box::pin(async move {
            let actor = request.actor;
            let body = request.body.clone();
            let key = request.key.cloned();
            let holding = self.holding.clone();
            let clock = self.clock.clone();
            let data = PgUnitOfWork::new(holding)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let body = body.clone();
                    let key = key.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        let mut repository = PgOwnerWrite::new(&mut *connection, &actor)?;
                        let receipt = execute_owner_write(
                            &actor,
                            &body,
                            key.as_ref(),
                            &mut repository,
                            clock.now(),
                        )
                        .await?;
                        drop(repository);
                        Ok(receipt)
                    })
                })
                .await
                .map_err(business)?;
            Ok(OwnerWriteResponse { data })
        })
    }
}

pub fn commerce_owner_write_composed_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    backend: Arc<dyn OwnerWriteBackend>,
) -> Result<Router, BusinessError> {
    commerce_owner_write_router(vec![OwnerWriteTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend,
    }])
}

pub fn commerce_owner_write_composed_router_with_session(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    backend: Arc<dyn OwnerWriteBackend>,
    session: Arc<dyn OwnerWriteSessionPort>,
) -> Result<Router, BusinessError> {
    commerce_owner_write_router_with_session(
        vec![OwnerWriteTarget {
            host: host.into(),
            holding_slug: holding_slug.into(),
            origin: origin.into(),
            backend,
        }],
        session,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    fn seeded_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("acme-co"));
        headers.insert(CONTEXT_USER, HeaderValue::from_static("user-1"));
        headers
    }

    #[tokio::test]
    async fn commerce_development_owner_write_session_resolves_seeded_context() {
        let headers = seeded_headers();
        let actor = DevelopmentCommerceOwnerWriteSessionPort
            .resolve("simulation.erpxbrowser.test", "simulation", &headers)
            .await
            .unwrap();
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.company_id, "acme-co");
        assert!(actor.commerce);
        assert!(actor.validate().is_ok());
    }

    #[tokio::test]
    async fn commerce_development_owner_write_session_denies_missing_and_duplicate() {
        let port = DevelopmentCommerceOwnerWriteSessionPort;
        let mut no_user = seeded_headers();
        no_user.remove(CONTEXT_USER);
        assert_eq!(
            port.resolve("simulation.erpxbrowser.test", "simulation", &no_user)
                .await
                .unwrap_err()
                .code,
            "COMMERCE_OWNER_WRITE_SESSION_REQUIRED"
        );
        let mut no_company = seeded_headers();
        no_company.remove(CONTEXT_COMPANY);
        assert_eq!(
            port.resolve("simulation.erpxbrowser.test", "simulation", &no_company)
                .await
                .unwrap_err()
                .code,
            "COMMERCE_OWNER_WRITE_SESSION_REQUIRED"
        );
        assert_eq!(
            port.resolve("simulation.erpxbrowser.test", "simulation", &HeaderMap::new())
                .await
                .unwrap_err()
                .code,
            "COMMERCE_OWNER_WRITE_SESSION_REQUIRED"
        );
        let mut duplicate_user = seeded_headers();
        duplicate_user.append(CONTEXT_USER, HeaderValue::from_static("user-2"));
        assert_eq!(
            port.resolve("simulation.erpxbrowser.test", "simulation", &duplicate_user)
                .await
                .unwrap_err()
                .code,
            "COMMERCE_OWNER_WRITE_SESSION_REQUIRED"
        );
        let mut duplicate_company = seeded_headers();
        duplicate_company.append(CONTEXT_COMPANY, HeaderValue::from_static("other-co"));
        assert_eq!(
            port.resolve(
                "simulation.erpxbrowser.test",
                "simulation",
                &duplicate_company
            )
            .await
            .unwrap_err()
            .code,
            "COMMERCE_OWNER_WRITE_SESSION_REQUIRED"
        );
        let headers = seeded_headers();
        assert_eq!(
            port.resolve("", "other", &headers)
                .await
                .unwrap_err()
                .code,
            "COMMERCE_OWNER_WRITE_SESSION_REQUIRED"
        );
    }

    #[tokio::test]
    async fn commerce_owner_write_session_selector_denies_outside_test_and_development() {
        let headers = seeded_headers();
        assert_eq!(
            commerce_owner_write_session(false)
                .resolve("simulation.erpxbrowser.test", "simulation", &headers)
                .await
                .unwrap_err()
                .code,
            "COMMERCE_OWNER_WRITE_SESSION_REQUIRED"
        );
        assert!(
            commerce_owner_write_session(true)
                .resolve("simulation.erpxbrowser.test", "simulation", &headers)
                .await
                .is_ok()
        );
    }
}
