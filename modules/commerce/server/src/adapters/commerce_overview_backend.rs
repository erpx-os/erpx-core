//! Owner-local `CommerceOverviewHttpBackend`: the TS `commerceOverview`
//! gates (session + `commerce.read`) behind composition ports, then the
//! retained SQL in `commerce_overview` on one unit.
//!
//! Binding map for the lead mount:
//! - `session`: `requireWorkContext(holdingSlug)` + `commerce.read`
//!   permission fact + `commerceOrderReadKinds` (`Some(csv)` of entitled
//!   kinds, `None` when enforcement is disabled -> TS fallback read).
//! - pool: the Holding write pool; [`PgCommerceOverviewTx`] runs
//!   `commerce_overview` on one unit.
use crate::adapters::commerce_overview::{CommerceOverviewScope, commerce_overview};
use crate::adapters::commerce_overview_http::{
    CommerceOverviewHttpBackend, CommerceOverviewHttpFuture, CommerceOverviewHttpRequest,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::sync::Arc;

pub type CommerceOverviewBackendFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "COMMERCE_OVERVIEW_SESSION_REQUIRED",
        "Use a current Commerce work session.",
    )
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_OVERVIEW_UNAVAILABLE",
        "The Commerce overview service is unavailable.",
    )
}
fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

/// Resolved WorkContext facts for one overview read. Composition builds
/// this from the session; the backend never mints it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceOverviewActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub commerce_read: bool,
    /// `commerceOrderReadKinds` CSV, or `None` when enforcement is
    /// disabled (TS finance-joined fallback read).
    pub order_kinds: Option<String>,
}

fn valid_actor(actor: &CommerceOverviewActor) -> bool {
    !actor.company_id.is_empty()
        && actor.company_id.chars().count() <= 200
        && !actor.company_id.chars().any(char::is_control)
        && actor
            .branch_id
            .as_deref()
            .is_none_or(|v| !v.is_empty() && v.chars().count() <= 200 && !v.chars().any(char::is_control))
        && actor
            .department_id
            .as_deref()
            .is_none_or(|v| !v.is_empty() && v.chars().count() <= 200 && !v.chars().any(char::is_control))
}

/// Session port: TS `requireWorkContext` + permission/kinds facts.
/// The default fails closed.
pub trait CommerceOverviewSessionPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        _request: CommerceOverviewHttpRequest<'a>,
    ) -> CommerceOverviewBackendFuture<'a, CommerceOverviewActor> {
        Box::pin(async { Err(session_required()) })
    }
}

/// Fail-closed session port: the trait default, verbatim.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceOverviewSession;

impl CommerceOverviewSessionPort for DenyCommerceOverviewSession {}

/// Owner transaction port: the retained overview SQL on the caller's
/// Holding pool.
pub trait CommerceOverviewTx: Send + Sync {
    fn overview<'a>(
        &'a self,
        scope: &'a CommerceOverviewScope,
    ) -> CommerceOverviewBackendFuture<'a, Value>;
}

/// Fail-closed transaction port: no pool, no rows.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceOverviewTx;

impl CommerceOverviewTx for DenyCommerceOverviewTx {
    fn overview<'a>(
        &'a self,
        _scope: &'a CommerceOverviewScope,
    ) -> CommerceOverviewBackendFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// PostgreSQL transaction runner: one unit per overview read.
pub struct PgCommerceOverviewTx {
    pool: DatabasePool,
}

impl PgCommerceOverviewTx {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl CommerceOverviewTx for PgCommerceOverviewTx {
    fn overview<'a>(
        &'a self,
        scope: &'a CommerceOverviewScope,
    ) -> CommerceOverviewBackendFuture<'a, Value> {
        let scope = scope.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let scope = scope.clone();
                Box::pin(async move { commerce_overview(&mut *connection, &scope).await })
            })
            .await
            .map_err(business)
        })
    }
}

/// Owner-local backend behind the overview router trait. Composition
/// pairs one instance with each registered Holding target;
/// `fail_closed()` is safe to mount before any port exists.
pub struct CommerceOverviewBackend {
    tx: Arc<dyn CommerceOverviewTx>,
    session: Arc<dyn CommerceOverviewSessionPort>,
}

impl CommerceOverviewBackend {
    /// Production wiring: PostgreSQL runner plus the session port.
    pub fn new(pool: DatabasePool, session: Arc<dyn CommerceOverviewSessionPort>) -> Self {
        Self::with_tx(Arc::new(PgCommerceOverviewTx::new(pool)), session)
    }

    /// Injected transaction runner (owner tests, single-pool mounts).
    pub fn with_tx(
        tx: Arc<dyn CommerceOverviewTx>,
        session: Arc<dyn CommerceOverviewSessionPort>,
    ) -> Self {
        Self { tx, session }
    }

    /// No pool and deny-by-default session: every path fails closed.
    pub fn fail_closed() -> Self {
        Self::with_tx(
            Arc::new(DenyCommerceOverviewTx),
            Arc::new(DenyCommerceOverviewSession),
        )
    }
}

impl CommerceOverviewHttpBackend for CommerceOverviewBackend {
    fn overview<'a>(
        &'a self,
        request: CommerceOverviewHttpRequest<'a>,
    ) -> CommerceOverviewHttpFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.session.resolve(request).await?;
            if !valid_actor(&actor) {
                return Err(session_required());
            }
            if !actor.commerce_read {
                return Err(permission_required());
            }
            let scope = CommerceOverviewScope {
                company_id: actor.company_id.clone(),
                branch_id: actor.branch_id.clone(),
                department_id: actor.department_id.clone(),
                order_kinds: actor.order_kinds.clone(),
            };
            self.tx.overview(&scope).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use std::sync::Mutex;

    struct FakeSession {
        actor: Result<CommerceOverviewActor, BusinessError>,
    }
    impl CommerceOverviewSessionPort for FakeSession {
        fn resolve<'a>(
            &'a self,
            _request: CommerceOverviewHttpRequest<'a>,
        ) -> CommerceOverviewBackendFuture<'a, CommerceOverviewActor> {
            let actor = self.actor.clone();
            Box::pin(async move { actor })
        }
    }

    struct FakeTx {
        seen: Arc<Mutex<Vec<CommerceOverviewScope>>>,
    }
    impl CommerceOverviewTx for FakeTx {
        fn overview<'a>(
            &'a self,
            scope: &'a CommerceOverviewScope,
        ) -> CommerceOverviewBackendFuture<'a, Value> {
            self.seen.lock().unwrap().push(scope.clone());
            Box::pin(async { Ok(serde_json::json!({"currency": "THB"})) })
        }
    }

    fn actor(read: bool) -> CommerceOverviewActor {
        CommerceOverviewActor {
            company_id: "co-1".into(),
            branch_id: Some("br-1".into()),
            department_id: None,
            commerce_read: read,
            order_kinds: Some("quote,sales".into()),
        }
    }

    fn request() -> CommerceOverviewHttpRequest<'static> {
        CommerceOverviewHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: Box::leak(Box::new(HeaderMap::new())),
        }
    }

    #[tokio::test]
    async fn commerce_overview_backend_success_without_read_fails_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = CommerceOverviewBackend::with_tx(
            Arc::new(FakeTx { seen: seen.clone() }),
            Arc::new(FakeSession {
                actor: Ok(actor(true)),
            }),
        );
        let value = backend.overview(request()).await.unwrap();
        assert_eq!(value, serde_json::json!({"currency": "THB"}));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [CommerceOverviewScope {
                company_id: "co-1".into(),
                branch_id: Some("br-1".into()),
                department_id: None,
                order_kinds: Some("quote,sales".into()),
            }]
        );

        let backend = CommerceOverviewBackend::with_tx(
            Arc::new(FakeTx { seen: seen.clone() }),
            Arc::new(FakeSession {
                actor: Ok(actor(false)),
            }),
        );
        let error = backend.overview(request()).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(
            error.message,
            "Your selected role does not grant this permission."
        );
        assert_eq!(seen.lock().unwrap().len(), 1);

        let denied = CommerceOverviewBackend::fail_closed();
        let error = denied.overview(request()).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "COMMERCE_OVERVIEW_SESSION_REQUIRED");
    }

    #[tokio::test]
    async fn commerce_overview_backend_invalid_actor_fails_closed() {
        let mut bad = actor(true);
        bad.company_id = String::new();
        let backend = CommerceOverviewBackend::with_tx(
            Arc::new(FakeTx {
                seen: Arc::new(Mutex::new(Vec::new())),
            }),
            Arc::new(FakeSession { actor: Ok(bad) }),
        );
        let error = backend.overview(request()).await.unwrap_err();
        assert_eq!(error.code, "COMMERCE_OVERVIEW_SESSION_REQUIRED");
    }
}
