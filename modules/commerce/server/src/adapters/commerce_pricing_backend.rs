//! Owner-local `CommercePricingHttpBackend`: the TS `pricingWorkspace`
//! gates behind composition ports, then the retained SQL in
//! `commerce_pricing` on one unit.
//!
//! Gate order mirrors TS exactly:
//! - enforcement on (`shadow`/`enforced`): Company scope first
//!   (`COMPANY_PRICING_SCOPE_REQUIRED`), then current-assignment
//!   authority for `commerce.read` + `commerce.sales`
//!   (`SALES_PRICING_ACCESS_CHANGED`), then the purchase history gate
//!   (`PACKAGE_REQUIRED`, enforced only);
//! - enforcement off (`disabled`): permission facts first
//!   (`PERMISSION_REQUIRED`), then Company scope. No `purchase` key.
//!
//! Binding map for the lead mount:
//! - `session`: `requireWorkContext(holdingSlug)` + permission /
//!   current-assignment facts (Sales pricing scope reads) +
//!   `commerce.approve` fact + `commercePackageEnforcementMode` +
//!   `readPurchasedAccesses('sales.orders')` when enforcement is on.
//! - pool: the Holding write pool; [`PgCommercePricingTx`] runs
//!   `commerce_pricing_workspace` on one unit.
use crate::adapters::commerce_pricing::commerce_pricing_workspace;
use crate::adapters::commerce_pricing_http::{
    CommercePricingHttpBackend, CommercePricingHttpFuture, CommercePricingHttpRequest,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::sync::Arc;

pub type CommercePricingBackendFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "COMMERCE_PRICING_SESSION_REQUIRED",
        "Use a current Commerce work session.",
    )
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_PRICING_UNAVAILABLE",
        "The Commerce pricing workspace service is unavailable.",
    )
}
fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}
fn company_scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_PRICING_SCOPE_REQUIRED",
        "Use a Company sales assignment to manage price lists.",
    )
}
fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "SALES_PRICING_ACCESS_CHANGED",
        "The original Company pricing assignment is no longer current.",
    )
}
fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "Sales retained pricing history is required.",
    )
}

/// TS `PackageEnforcementMode` (`commercePackageEnforcementMode`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommercePricingMode {
    Disabled,
    Shadow,
    Enforced,
}

/// TS `readPurchasedAccesses('sales.orders')` facts, composition-supplied.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommercePricingPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

/// Resolved WorkContext facts for one pricing read. Composition builds
/// this from the session; the backend never mints it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommercePricingActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub commerce_read: bool,
    pub commerce_sales: bool,
    pub can_approve: bool,
    /// Both pricing scope reads still resolve the actor's assignment.
    pub current: bool,
    pub mode: CommercePricingMode,
    /// `Some` exactly when enforcement is on (TS `purchase` spread).
    pub purchase: Option<CommercePricingPurchase>,
}

fn valid_actor(actor: &CommercePricingActor) -> bool {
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
        && actor.purchase.as_ref().is_none_or(|p| {
            !p.revision.is_empty()
                && p.revision.chars().count() <= 200
                && !p.revision.chars().any(char::is_control)
        })
}

fn scoped(actor: &CommercePricingActor) -> bool {
    actor.branch_id.is_none() && actor.department_id.is_none()
}

/// TS gate order (see module doc). `Purchase` is absent when disabled.
fn authorize(actor: &CommercePricingActor) -> Result<(), BusinessError> {
    if actor.mode == CommercePricingMode::Disabled {
        if !actor.commerce_read || !actor.commerce_sales {
            return Err(permission_required());
        }
        if !scoped(actor) {
            return Err(company_scope_required());
        }
        return Ok(());
    }
    if !scoped(actor) {
        return Err(company_scope_required());
    }
    if !actor.commerce_read || !actor.commerce_sales || !actor.current {
        return Err(access_changed());
    }
    if actor.mode == CommercePricingMode::Enforced
        && !actor.purchase.as_ref().is_some_and(|p| p.history)
    {
        return Err(package_required());
    }
    Ok(())
}

/// Session port: TS `requireWorkContext` + permission/current/purchase
/// facts. The default fails closed.
pub trait CommercePricingSessionPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        _request: CommercePricingHttpRequest<'a>,
    ) -> CommercePricingBackendFuture<'a, CommercePricingActor> {
        Box::pin(async { Err(session_required()) })
    }
}

/// Fail-closed session port: the trait default, verbatim.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommercePricingSession;

impl CommercePricingSessionPort for DenyCommercePricingSession {}

/// Owner transaction port: the retained workspace SQL on the caller's
/// Holding pool.
pub trait CommercePricingTx: Send + Sync {
    fn workspace<'a>(
        &'a self,
        company_id: &'a str,
        can_approve: bool,
    ) -> CommercePricingBackendFuture<'a, Value>;
}

/// Fail-closed transaction port: no pool, no rows.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommercePricingTx;

impl CommercePricingTx for DenyCommercePricingTx {
    fn workspace<'a>(
        &'a self,
        _company_id: &'a str,
        _can_approve: bool,
    ) -> CommercePricingBackendFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// PostgreSQL transaction runner: one unit per workspace read.
pub struct PgCommercePricingTx {
    pool: DatabasePool,
}

impl PgCommercePricingTx {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl CommercePricingTx for PgCommercePricingTx {
    fn workspace<'a>(
        &'a self,
        company_id: &'a str,
        can_approve: bool,
    ) -> CommercePricingBackendFuture<'a, Value> {
        let company_id = company_id.to_owned();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let can_approve = can_approve;
                Box::pin(async move {
                    commerce_pricing_workspace(&mut *connection, &company_id, can_approve).await
                })
            })
            .await
            .map_err(business)
        })
    }
}

/// Owner-local backend behind the pricing router trait. Composition
/// pairs one instance with each registered Holding target;
/// `fail_closed()` is safe to mount before any port exists.
pub struct CommercePricingBackend {
    tx: Arc<dyn CommercePricingTx>,
    session: Arc<dyn CommercePricingSessionPort>,
}

impl CommercePricingBackend {
    /// Production wiring: PostgreSQL runner plus the session port.
    pub fn new(pool: DatabasePool, session: Arc<dyn CommercePricingSessionPort>) -> Self {
        Self::with_tx(Arc::new(PgCommercePricingTx::new(pool)), session)
    }

    /// Injected transaction runner (owner tests, single-pool mounts).
    pub fn with_tx(
        tx: Arc<dyn CommercePricingTx>,
        session: Arc<dyn CommercePricingSessionPort>,
    ) -> Self {
        Self { tx, session }
    }

    /// No pool and deny-by-default session: every path fails closed.
    pub fn fail_closed() -> Self {
        Self::with_tx(
            Arc::new(DenyCommercePricingTx),
            Arc::new(DenyCommercePricingSession),
        )
    }
}

impl CommercePricingHttpBackend for CommercePricingBackend {
    fn workspace<'a>(
        &'a self,
        request: CommercePricingHttpRequest<'a>,
    ) -> CommercePricingHttpFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.session.resolve(request).await?;
            if !valid_actor(&actor) {
                return Err(session_required());
            }
            authorize(&actor)?;
            let mut view = self
                .tx
                .workspace(&actor.company_id, actor.can_approve)
                .await?;
            if actor.mode != CommercePricingMode::Disabled {
                let purchase = actor.purchase.as_ref().ok_or_else(package_required)?;
                if let Value::Object(object) = &mut view {
                    object.insert(
                        "purchase".into(),
                        serde_json::json!({
                            "newWork": purchase.new_work,
                            "settleExisting": purchase.settle_existing,
                            "history": purchase.history,
                            "revision": purchase.revision,
                        }),
                    );
                }
            }
            Ok(view)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use std::sync::Mutex;

    struct FakeSession {
        actor: Result<CommercePricingActor, BusinessError>,
    }
    impl CommercePricingSessionPort for FakeSession {
        fn resolve<'a>(
            &'a self,
            _request: CommercePricingHttpRequest<'a>,
        ) -> CommercePricingBackendFuture<'a, CommercePricingActor> {
            let actor = self.actor.clone();
            Box::pin(async move { actor })
        }
    }

    struct FakeTx {
        seen: Arc<Mutex<Vec<(String, bool)>>>,
    }
    impl CommercePricingTx for FakeTx {
        fn workspace<'a>(
            &'a self,
            company_id: &'a str,
            can_approve: bool,
        ) -> CommercePricingBackendFuture<'a, Value> {
            self.seen
                .lock()
                .unwrap()
                .push((company_id.to_owned(), can_approve));
            Box::pin(async move {
                Ok(serde_json::json!({
                    "lists": [], "items": [], "products": [], "customers": [],
                    "currency": "THB", "canApprove": can_approve,
                }))
            })
        }
    }

    fn actor() -> CommercePricingActor {
        CommercePricingActor {
            company_id: "co-1".into(),
            branch_id: None,
            department_id: None,
            commerce_read: true,
            commerce_sales: true,
            can_approve: true,
            current: true,
            mode: CommercePricingMode::Disabled,
            purchase: None,
        }
    }

    fn purchase(history: bool) -> CommercePricingPurchase {
        CommercePricingPurchase {
            new_work: true,
            settle_existing: true,
            history,
            revision: "rev-1".into(),
        }
    }

    fn request() -> CommercePricingHttpRequest<'static> {
        CommercePricingHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers: Box::leak(Box::new(HeaderMap::new())),
        }
    }

    async fn run(actor: CommercePricingActor) -> Result<Value, BusinessError> {
        let backend = CommercePricingBackend::with_tx(
            Arc::new(FakeTx {
                seen: Arc::new(Mutex::new(Vec::new())),
            }),
            Arc::new(FakeSession { actor: Ok(actor) }),
        );
        backend.workspace(request()).await
    }

    #[tokio::test]
    async fn commerce_pricing_disabled_success_omits_purchase() {
        let value = run(actor()).await.unwrap();
        assert_eq!(value.get("purchase"), None);
        assert_eq!(value["currency"], "THB");
        assert_eq!(value["canApprove"], true);
    }

    #[tokio::test]
    async fn commerce_pricing_gate_order_and_codes() {
        // Disabled: permission before Company scope.
        let mut disabled = actor();
        disabled.commerce_sales = false;
        disabled.branch_id = Some("br-1".into());
        assert_eq!(run(disabled).await.unwrap_err().code, "PERMISSION_REQUIRED");

        // Disabled: scope after permission passes.
        let mut disabled = actor();
        disabled.department_id = Some("dep-1".into());
        assert_eq!(
            run(disabled).await.unwrap_err().code,
            "COMPANY_PRICING_SCOPE_REQUIRED"
        );

        // Enforced: Company scope before current-assignment authority.
        let mut enforced = actor();
        enforced.mode = CommercePricingMode::Enforced;
        enforced.branch_id = Some("br-1".into());
        enforced.current = false;
        enforced.purchase = Some(purchase(true));
        assert_eq!(
            run(enforced).await.unwrap_err().code,
            "COMPANY_PRICING_SCOPE_REQUIRED"
        );

        // Enforced: stale assignment.
        let mut enforced = actor();
        enforced.mode = CommercePricingMode::Enforced;
        enforced.current = false;
        enforced.purchase = Some(purchase(true));
        assert_eq!(
            run(enforced).await.unwrap_err().code,
            "SALES_PRICING_ACCESS_CHANGED"
        );

        // Enforced: no retained-pricing history.
        let mut enforced = actor();
        enforced.mode = CommercePricingMode::Enforced;
        enforced.purchase = Some(purchase(false));
        assert_eq!(run(enforced).await.unwrap_err().code, "PACKAGE_REQUIRED");

        // Shadow: purchase spread present.
        let mut shadow = actor();
        shadow.mode = CommercePricingMode::Shadow;
        shadow.purchase = Some(purchase(false));
        let value = run(shadow).await.unwrap();
        assert_eq!(value["purchase"]["history"], false);
        assert_eq!(value["purchase"]["revision"], "rev-1");
    }

    #[tokio::test]
    async fn commerce_pricing_fail_closed_session() {
        let backend = CommercePricingBackend::fail_closed();
        let error = backend.workspace(request()).await.unwrap_err();
        assert_eq!(error.code, "COMMERCE_PRICING_SESSION_REQUIRED");
    }
}
