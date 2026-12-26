//! Owner-local `SalesServiceProductsHttpBackend`: the full TS
//! `salesServiceProducts` view behind the commerce router trait.
//!
//! The router owns only transport facts. This backend owns the remaining
//! TS steps (`adapters/sales-service-products.ts` `salesServiceProducts`)
//! behind three composition ports, each fail-closed by default:
//! - session: resolve the WorkContext actor, re-resolve queued authority
//!   (`refresh`), `commerce.read` / `commerce.sales` / `inventory.prepare`
//!   permission facts. Missing read/sales -> `authority-required` view.
//! - purchase: `sales.quotes`, `sales.orders`, `finance.sales-posting`
//!   history/new-work access. Any history gap -> `purchase-required` view.
//! - finance: effective Sales posting defaults (`effective_currency` plus
//!   the source `image`). No effective defaults -> still `available` with
//!   `unavailableReason: "sales-posting-required"`, `currency: null`.
//!
//! `contextKey` is the TS hex SHA-256 of `[authorityImage, finance.image]`
//! and `canCreate` is `!departmentId && finance.effective &&
//! inventory.prepare && every capability newWork`; when that holds the
//! write authority is re-checked and, unlike TS (which throws), a failed
//! write refresh only lowers `canCreate` to false on this read. Authority
//! or finance image drift between the two reads is the TS `changed` 409.
//!
//! Binding map for the lead mount:
//! - `session`: `requireWorkContext(holdingSlug)` + queued-authority
//!   refresh + `hasPermission`/`requirePermission` facts + production
//!   module enablement (`sales`/`finance`, plus `inventory` on write).
//!   `authority`/`iam` JSON values feed `authorityImage` verbatim.
//! - `purchase`: `readPurchasedAccesses('enforced', …)` /
//!   `checkPurchasedCapability(…, 'history')` for [`CAPABILITIES`].
//! - `finance`: `salesServiceProductFinanceSource` (currency of the
//!   effective joined facts + `JSON.stringify([effective, reference])`).
//! - pool: the Holding write pool; [`PgSalesServiceProductsTx`] runs the
//!   retained `list_sales_service_products` / `create_sales_service_product`
//!   on one serializable unit.
use crate::adapters::sales_service_products::{
    create_sales_service_product, list_sales_service_products,
};
use crate::adapters::sales_service_products_http::{
    SalesServiceProductsHttpBackend, SalesServiceProductsHttpFuture,
    SalesServiceProductsHttpRequest,
};
use crate::domain::sales_service_products::{
    SalesServiceProductsView, SalesServiceUnavailableReason, authority_image as image_of, changed,
    context_key,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// TS purchase capabilities gating the catalogue, in TS order.
pub const CAPABILITIES: [&str; 3] = ["sales.quotes", "sales.orders", "finance.sales-posting"];

pub type SalesServiceProductsBackendFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "COMMERCE_SALES_SERVICE_PRODUCTS_SESSION_REQUIRED",
        "Use a current Sales work session.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_SALES_SERVICE_PRODUCTS_UNAVAILABLE",
        "The Sales service product catalogue is unavailable.",
    )
}

fn finance_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "COMMERCE_SETUP_REQUIRED",
        "Prepare and independently approve service Sales posting defaults first.",
    )
}

fn department_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "SALES_SERVICE_SCOPE_REQUIRED",
        "Use a current Company or Branch Sales assignment.",
    )
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// Resolved WorkContext facts for one catalogue read. Composition builds
/// this from the session; the backend never mints it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SalesServiceProductsActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub role: String,
    /// TS `actor.authority ?? null`, verbatim JSON.
    pub authority: Value,
    /// TS `actor.iam`, verbatim JSON (`null` when absent).
    pub iam: Value,
    pub commerce_read: bool,
    pub commerce_sales: bool,
    pub inventory_prepare: bool,
}

impl SalesServiceProductsActor {
    pub fn authority_image(&self) -> String {
        image_of(
            &self.company_id,
            self.branch_id.as_deref(),
            self.department_id.as_deref(),
            &self.user_id,
            &self.assignment_id,
            &self.role,
            &self.authority,
            &self.iam,
        )
    }
}

fn valid_actor(actor: &SalesServiceProductsActor) -> bool {
    !actor.user_id.is_empty()
        && actor.user_id.chars().count() <= 200
        && !actor.company_id.is_empty()
        && actor.company_id.chars().count() <= 200
        && !actor.user_id.chars().any(char::is_control)
        && !actor.company_id.chars().any(char::is_control)
}

/// Session port: TS `requireWorkContext` + `authority()` re-resolution.
/// Every default fails closed.
pub trait SalesServiceProductsSessionPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        _request: SalesServiceProductsHttpRequest<'a>,
    ) -> SalesServiceProductsBackendFuture<'a, SalesServiceProductsActor> {
        Box::pin(async { Err(session_required()) })
    }
    /// Re-resolve queued authority for `actor`. `write` adds the
    /// `inventory.prepare` permission and the `inventory` module gate.
    fn refresh<'a>(
        &'a self,
        _actor: &'a SalesServiceProductsActor,
        _write: bool,
    ) -> SalesServiceProductsBackendFuture<'a, SalesServiceProductsActor> {
        Box::pin(async { Err(session_required()) })
    }
}

/// Fail-closed session port: the trait defaults, verbatim.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenySalesServiceProductsSession;

impl SalesServiceProductsSessionPort for DenySalesServiceProductsSession {}

/// One purchased capability's TS `readPurchasedAccesses` facts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PurchasedAccess {
    pub history: bool,
    pub new_work: bool,
}

/// Purchase port for [`CAPABILITIES`], in TS order. Every default fails
/// closed; a wrong-length access list is a purchase gate failure.
pub trait SalesServiceProductsPurchasePort: Send + Sync {
    fn access<'a>(
        &'a self,
        _company_id: &'a str,
    ) -> SalesServiceProductsBackendFuture<'a, Vec<PurchasedAccess>> {
        Box::pin(async { Err(unavailable()) })
    }
    /// TS `checkPurchasedCapability(…, purpose: 'history')` re-check.
    fn confirm_history<'a>(
        &'a self,
        _company_id: &'a str,
    ) -> SalesServiceProductsBackendFuture<'a, ()> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed purchase port: the trait defaults, verbatim.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenySalesServiceProductsPurchase;

impl SalesServiceProductsPurchasePort for DenySalesServiceProductsPurchase {}

/// Finance port facts: TS `salesServiceProductFinanceSource` reduced to
/// the effective document currency and the drift `image`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SalesServiceProductFinance {
    pub effective_currency: Option<String>,
    pub image: String,
}

impl SalesServiceProductFinance {
    /// Effective currency; an empty currency is no effective defaults.
    pub fn effective(&self) -> Option<&str> {
        self.effective_currency.as_deref().filter(|c| !c.is_empty())
    }
}

/// Finance gate port. The default fails closed.
pub trait SalesServiceProductsFinancePort: Send + Sync {
    fn source<'a>(
        &'a self,
        _company_id: &'a str,
    ) -> SalesServiceProductsBackendFuture<'a, SalesServiceProductFinance> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed finance port: the trait default, verbatim.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenySalesServiceProductsFinance;

impl SalesServiceProductsFinancePort for DenySalesServiceProductsFinance {}

/// Owner transaction port: the retained serializable catalogue reads and
/// the create write on the caller's Holding pool.
pub trait SalesServiceProductsTx: Send + Sync {
    fn products<'a>(
        &'a self,
        company_id: &'a str,
    ) -> SalesServiceProductsBackendFuture<'a, Vec<Value>>;
    fn create<'a>(
        &'a self,
        company_id: &'a str,
        actor_id: &'a str,
        input: &'a Value,
        key: &'a str,
        now: i64,
    ) -> SalesServiceProductsBackendFuture<'a, Value>;
}

/// Fail-closed transaction port: no pool, no rows.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenySalesServiceProductsTx;

impl SalesServiceProductsTx for DenySalesServiceProductsTx {
    fn products<'a>(
        &'a self,
        _company_id: &'a str,
    ) -> SalesServiceProductsBackendFuture<'a, Vec<Value>> {
        Box::pin(async { Err(unavailable()) })
    }
    fn create<'a>(
        &'a self,
        _company_id: &'a str,
        _actor_id: &'a str,
        _input: &'a Value,
        _key: &'a str,
        _now: i64,
    ) -> SalesServiceProductsBackendFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// PostgreSQL transaction runner: one serializable unit per operation.
pub struct PgSalesServiceProductsTx {
    pool: DatabasePool,
}

impl PgSalesServiceProductsTx {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl SalesServiceProductsTx for PgSalesServiceProductsTx {
    fn products<'a>(
        &'a self,
        company_id: &'a str,
    ) -> SalesServiceProductsBackendFuture<'a, Vec<Value>> {
        let company_id = company_id.to_owned();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            let value = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company_id = company_id.clone();
                    Box::pin(async move {
                        list_sales_service_products(&mut *connection, &company_id).await
                    })
                })
                .await
                .map_err(business)?;
            Ok(value
                .get("products")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default())
        })
    }

    fn create<'a>(
        &'a self,
        company_id: &'a str,
        actor_id: &'a str,
        input: &'a Value,
        key: &'a str,
        now: i64,
    ) -> SalesServiceProductsBackendFuture<'a, Value> {
        let company_id = company_id.to_owned();
        let actor_id = actor_id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let actor_id = actor_id.clone();
                let input = input.clone();
                let key = key.clone();
                Box::pin(async move {
                    create_sales_service_product(
                        &mut *connection,
                        &company_id,
                        &actor_id,
                        &input,
                        &key,
                        now,
                    )
                    .await
                })
            })
            .await
            .map_err(business)
        })
    }
}

/// Owner-local backend behind the sales-service-products router trait.
/// Composition pairs one instance with each registered Holding target;
/// `fail_closed()` is safe to mount before any port exists.
pub struct SalesServiceProductsBackend {
    tx: Arc<dyn SalesServiceProductsTx>,
    session: Arc<dyn SalesServiceProductsSessionPort>,
    purchase: Arc<dyn SalesServiceProductsPurchasePort>,
    finance: Arc<dyn SalesServiceProductsFinancePort>,
}

impl SalesServiceProductsBackend {
    /// Production wiring: PostgreSQL serializable runner plus the three
    /// composition gate ports.
    pub fn new(
        pool: DatabasePool,
        session: Arc<dyn SalesServiceProductsSessionPort>,
        purchase: Arc<dyn SalesServiceProductsPurchasePort>,
        finance: Arc<dyn SalesServiceProductsFinancePort>,
    ) -> Self {
        Self::with_tx(
            Arc::new(PgSalesServiceProductsTx::new(pool)),
            session,
            purchase,
            finance,
        )
    }

    /// Injected transaction runner (owner tests, single-pool mounts).
    pub fn with_tx(
        tx: Arc<dyn SalesServiceProductsTx>,
        session: Arc<dyn SalesServiceProductsSessionPort>,
        purchase: Arc<dyn SalesServiceProductsPurchasePort>,
        finance: Arc<dyn SalesServiceProductsFinancePort>,
    ) -> Self {
        Self {
            tx,
            session,
            purchase,
            finance,
        }
    }

    /// No pool and deny-by-default ports: every path fails closed.
    pub fn fail_closed() -> Self {
        Self::with_tx(
            Arc::new(DenySalesServiceProductsTx),
            Arc::new(DenySalesServiceProductsSession),
            Arc::new(DenySalesServiceProductsPurchase),
            Arc::new(DenySalesServiceProductsFinance),
        )
    }

    async fn resolve_actor(
        &self,
        request: SalesServiceProductsHttpRequest<'_>,
    ) -> Result<SalesServiceProductsActor, BusinessError> {
        let actor = self.session.resolve(request).await?;
        if !valid_actor(&actor) {
            return Err(session_required());
        }
        Ok(actor)
    }

    async fn view(
        &self,
        actor: &SalesServiceProductsActor,
    ) -> Result<SalesServiceProductsView, BusinessError> {
        let company_id = actor.company_id.clone();
        let empty = |reason| SalesServiceProductsView::unavailable(&company_id, reason);
        if !actor.commerce_read || !actor.commerce_sales {
            return Ok(empty(SalesServiceUnavailableReason::AuthorityRequired));
        }
        let current = match self.session.refresh(actor, false).await {
            Ok(current)
                if valid_actor(&current) && current.commerce_read && current.commerce_sales =>
            {
                current
            }
            _ => return Ok(empty(SalesServiceUnavailableReason::AuthorityRequired)),
        };
        let access = self.purchase.access(&company_id).await?;
        if access.len() != CAPABILITIES.len() || !access.iter().all(|a| a.history) {
            return Ok(empty(SalesServiceUnavailableReason::PurchaseRequired));
        }
        let finance = self.finance.source(&company_id).await?;
        let products = self.tx.products(&company_id).await?;
        let effective = finance.effective().map(str::to_owned);
        let mut can_create = current.department_id.is_none()
            && effective.is_some()
            && current.inventory_prepare
            && access.iter().all(|a| a.new_work);
        if can_create && self.session.refresh(&current, true).await.is_err() {
            can_create = false;
        }
        let drifted = match self.session.refresh(actor, false).await {
            Ok(again) => again.authority_image() != current.authority_image(),
            Err(_) => true,
        };
        if drifted || finance.image != self.finance.source(&company_id).await?.image {
            return Err(changed());
        }
        if self.purchase.confirm_history(&company_id).await.is_err() {
            return Ok(empty(SalesServiceUnavailableReason::PurchaseRequired));
        }
        Ok(SalesServiceProductsView {
            company_id,
            available: true,
            context_key: Some(context_key(&current.authority_image(), &finance.image)),
            currency: effective,
            can_create,
            products,
            unavailable_reason: if finance.effective().is_some() {
                None
            } else {
                Some(SalesServiceUnavailableReason::SalesPostingRequired)
            },
        })
    }
}

impl SalesServiceProductsHttpBackend for SalesServiceProductsBackend {
    fn list<'a>(
        &'a self,
        request: SalesServiceProductsHttpRequest<'a>,
    ) -> SalesServiceProductsHttpFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.resolve_actor(request).await?;
            Ok(self.view(&actor).await?.to_value())
        })
    }

    fn create<'a>(
        &'a self,
        request: SalesServiceProductsHttpRequest<'a>,
    ) -> SalesServiceProductsHttpFuture<'a, Value> {
        Box::pin(async move {
            let body = request.body.cloned().unwrap_or(Value::Null);
            let key = request
                .key
                .map(|k| k.as_str().to_owned())
                .unwrap_or_default();
            let actor = self.resolve_actor(request).await?;
            if actor.department_id.is_some() {
                return Err(department_forbidden());
            }
            let current = self.session.refresh(&actor, true).await?;
            if !valid_actor(&current) || current.department_id.is_some() {
                return Err(department_forbidden());
            }
            let access = self.purchase.access(&current.company_id).await?;
            if access.len() != CAPABILITIES.len() || !access.iter().all(|a| a.new_work) {
                return Err(unavailable());
            }
            if self
                .finance
                .source(&current.company_id)
                .await?
                .effective()
                .is_none()
            {
                return Err(finance_required());
            }
            self.tx
                .create(
                    &current.company_id,
                    &current.user_id,
                    &body,
                    &key,
                    now_millis(),
                )
                .await
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use erpx_platform_shared_server::public::CommandKey;
    use serde_json::json;
    use erpx_platform_runtime_server::public::postgres::{
        MigrationTrack, load_migrations, migrate_database,
    };
    use std::collections::VecDeque;
    use std::sync::Mutex;

    const COMPANY: &str = "co-1";

    fn actor() -> SalesServiceProductsActor {
        SalesServiceProductsActor {
            user_id: "u-1".into(),
            company_id: COMPANY.into(),
            branch_id: Some("br-1".into()),
            department_id: None,
            assignment_id: "as-1".into(),
            role: "sales_manager".into(),
            authority: Value::Null,
            iam: Value::Null,
            commerce_read: true,
            commerce_sales: true,
            inventory_prepare: true,
        }
    }

    struct StubSession {
        actor: SalesServiceProductsActor,
        read_queue: Mutex<VecDeque<Result<SalesServiceProductsActor, BusinessError>>>,
        write_ok: bool,
    }

    impl StubSession {
        fn new(actor: SalesServiceProductsActor) -> Self {
            Self {
                actor,
                read_queue: Mutex::new(VecDeque::new()),
                write_ok: true,
            }
        }
        fn with_reads(
            actor: SalesServiceProductsActor,
            reads: Vec<SalesServiceProductsActor>,
        ) -> Self {
            Self {
                actor,
                read_queue: Mutex::new(reads.into_iter().map(Ok).collect()),
                write_ok: true,
            }
        }
    }

    impl SalesServiceProductsSessionPort for StubSession {
        fn resolve<'a>(
            &'a self,
            _: SalesServiceProductsHttpRequest<'a>,
        ) -> SalesServiceProductsBackendFuture<'a, SalesServiceProductsActor> {
            Box::pin(async move { Ok(self.actor.clone()) })
        }
        fn refresh<'a>(
            &'a self,
            actor: &'a SalesServiceProductsActor,
            write: bool,
        ) -> SalesServiceProductsBackendFuture<'a, SalesServiceProductsActor> {
            if write {
                let ok = self.write_ok;
                let actor = actor.clone();
                Box::pin(async move {
                    if ok {
                        Ok(actor)
                    } else {
                        Err(session_required())
                    }
                })
            } else {
                let next = self.read_queue.lock().unwrap().pop_front();
                Box::pin(async move { next.unwrap_or_else(|| Ok(actor.clone())) })
            }
        }
    }

    struct StubPurchase {
        access: Vec<PurchasedAccess>,
        confirm_ok: bool,
        access_calls: Arc<Mutex<usize>>,
    }

    impl StubPurchase {
        fn ok() -> Self {
            Self {
                access: vec![
                    PurchasedAccess {
                        history: true,
                        new_work: true
                    };
                    3
                ],
                confirm_ok: true,
                access_calls: Arc::new(Mutex::new(0)),
            }
        }
    }

    impl SalesServiceProductsPurchasePort for StubPurchase {
        fn access<'a>(
            &'a self,
            _: &'a str,
        ) -> SalesServiceProductsBackendFuture<'a, Vec<PurchasedAccess>> {
            *self.access_calls.lock().unwrap() += 1;
            let access = self.access.clone();
            Box::pin(async move { Ok(access) })
        }
        fn confirm_history<'a>(&'a self, _: &'a str) -> SalesServiceProductsBackendFuture<'a, ()> {
            let ok = self.confirm_ok;
            Box::pin(async move { if ok { Ok(()) } else { Err(unavailable()) } })
        }
    }

    struct StubFinance {
        sources: Mutex<Vec<SalesServiceProductFinance>>,
    }

    impl StubFinance {
        fn one(source: SalesServiceProductFinance) -> Self {
            Self {
                sources: Mutex::new(vec![source]),
            }
        }
    }

    impl SalesServiceProductsFinancePort for StubFinance {
        fn source<'a>(
            &'a self,
            _: &'a str,
        ) -> SalesServiceProductsBackendFuture<'a, SalesServiceProductFinance> {
            let mut sources = self.sources.lock().unwrap();
            let source = if sources.len() > 1 {
                sources.remove(0)
            } else {
                sources[0].clone()
            };
            Box::pin(async move { Ok(source) })
        }
    }

    #[derive(Default)]
    struct FakeTx {
        products: Vec<Value>,
        product_calls: Arc<Mutex<usize>>,
        create_calls: Arc<Mutex<usize>>,
    }

    impl SalesServiceProductsTx for FakeTx {
        fn products<'a>(&'a self, _: &'a str) -> SalesServiceProductsBackendFuture<'a, Vec<Value>> {
            *self.product_calls.lock().unwrap() += 1;
            let products = self.products.clone();
            Box::pin(async move { Ok(products) })
        }
        fn create<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a Value,
            _: &'a str,
            _: i64,
        ) -> SalesServiceProductsBackendFuture<'a, Value> {
            *self.create_calls.lock().unwrap() += 1;
            Box::pin(async { Ok(json!({"id": "products-k1", "version": 1})) })
        }
    }

    fn finance(currency: Option<&str>) -> SalesServiceProductFinance {
        SalesServiceProductFinance {
            effective_currency: currency.map(str::to_owned),
            image: "fin-image".into(),
        }
    }

    fn backend(
        session: Arc<StubSession>,
        purchase: Arc<StubPurchase>,
        finance: Arc<StubFinance>,
        tx: Arc<FakeTx>,
    ) -> SalesServiceProductsBackend {
        SalesServiceProductsBackend::with_tx(tx, session, purchase, finance)
    }

    fn happy() -> (SalesServiceProductsBackend, Arc<FakeTx>) {
        let tx = Arc::new(FakeTx {
            products: vec![
                json!({"id":"p1","sku":"SVC-1","name":"Support","unit":"each","priceMinor":1000,"taxBps":0,"status":"active","version":1}),
            ],
            ..FakeTx::default()
        });
        (
            backend(
                Arc::new(StubSession::new(actor())),
                Arc::new(StubPurchase::ok()),
                Arc::new(StubFinance::one(finance(Some("THB")))),
                tx.clone(),
            ),
            tx,
        )
    }

    async fn list(backend: &SalesServiceProductsBackend) -> Result<Value, BusinessError> {
        let headers = HeaderMap::new();
        backend
            .list(SalesServiceProductsHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                body: None,
                key: None,
            })
            .await
    }

    async fn create(
        backend: &SalesServiceProductsBackend,
        body: &Value,
    ) -> Result<Value, BusinessError> {
        let headers = HeaderMap::new();
        let key = CommandKey::new("key-0001").unwrap();
        backend
            .create(SalesServiceProductsHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                body: Some(body),
                key: Some(&key),
            })
            .await
    }

    #[tokio::test]
    async fn happy_path_returns_full_view_with_context_currency_and_can_create() {
        let (backend, tx) = happy();
        let view = list(&backend).await.expect("view");
        assert_eq!(view["companyId"], COMPANY);
        assert_eq!(view["available"], true);
        assert_eq!(view["currency"], "THB");
        assert_eq!(view["canCreate"], true);
        assert!(view["unavailableReason"].is_null());
        assert_eq!(view["products"][0]["sku"], "SVC-1");
        assert_eq!(
            view["contextKey"],
            context_key(&actor().authority_image(), "fin-image")
        );
        assert_eq!(*tx.product_calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn missing_read_or_sales_permission_is_authority_required_view() {
        for mutate in [
            (|a: &mut SalesServiceProductsActor| a.commerce_read = false) as fn(&mut _),
            (|a: &mut SalesServiceProductsActor| a.commerce_sales = false) as fn(&mut _),
        ] {
            let mut a = actor();
            mutate(&mut a);
            let purchase = Arc::new(StubPurchase::ok());
            let tx = Arc::new(FakeTx::default());
            let backend = backend(
                Arc::new(StubSession::new(a)),
                purchase.clone(),
                Arc::new(StubFinance::one(finance(Some("THB")))),
                tx.clone(),
            );
            let view = list(&backend).await.expect("view");
            assert_eq!(view["available"], false);
            assert_eq!(view["unavailableReason"], "authority-required");
            assert_eq!(view["canCreate"], false);
            assert!(view["contextKey"].is_null() && view["currency"].is_null());
            assert_eq!(view["products"], json!([]));
            assert_eq!(*tx.product_calls.lock().unwrap(), 0);
            assert_eq!(*purchase.access_calls.lock().unwrap(), 0);
        }
    }

    #[tokio::test]
    async fn refresh_failure_is_authority_required_view() {
        let backend = backend(
            Arc::new(StubSession {
                actor: actor(),
                read_queue: Mutex::new(VecDeque::from([Err(session_required())])),
                write_ok: true,
            }),
            Arc::new(StubPurchase::ok()),
            Arc::new(StubFinance::one(finance(Some("THB")))),
            Arc::new(FakeTx::default()),
        );
        let view = list(&backend).await.expect("view");
        assert_eq!(view["unavailableReason"], "authority-required");
        assert_eq!(view["available"], false);
    }

    #[tokio::test]
    async fn purchase_history_gap_is_purchase_required_view_before_finance() {
        let mut purchase = StubPurchase::ok();
        purchase.access[1].history = false;
        let tx = Arc::new(FakeTx::default());
        let backend = backend(
            Arc::new(StubSession::new(actor())),
            Arc::new(purchase),
            Arc::new(StubFinance::one(finance(Some("THB")))),
            tx.clone(),
        );
        let view = list(&backend).await.expect("view");
        assert_eq!(view["unavailableReason"], "purchase-required");
        assert_eq!(view["available"], false);
        assert_eq!(view["products"], json!([]));
        assert_eq!(*tx.product_calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn confirm_history_failure_is_purchase_required_view() {
        let mut purchase = StubPurchase::ok();
        purchase.confirm_ok = false;
        let backend = backend(
            Arc::new(StubSession::new(actor())),
            Arc::new(purchase),
            Arc::new(StubFinance::one(finance(Some("THB")))),
            Arc::new(FakeTx::default()),
        );
        let view = list(&backend).await.expect("view");
        assert_eq!(view["unavailableReason"], "purchase-required");
        assert_eq!(view["available"], false);
    }

    #[tokio::test]
    async fn no_effective_finance_is_available_with_sales_posting_required() {
        let backend = backend(
            Arc::new(StubSession::new(actor())),
            Arc::new(StubPurchase::ok()),
            Arc::new(StubFinance::one(finance(None))),
            Arc::new(FakeTx {
                products: vec![json!({"id":"p1"})],
                ..FakeTx::default()
            }),
        );
        let view = list(&backend).await.expect("view");
        assert_eq!(view["available"], true);
        assert_eq!(view["unavailableReason"], "sales-posting-required");
        assert!(view["currency"].is_null());
        assert_eq!(view["canCreate"], false);
        assert_eq!(view["products"][0]["id"], "p1");
        assert!(view["contextKey"].as_str().is_some_and(|k| k.chars().count() == 64));
    }

    #[tokio::test]
    async fn can_create_false_for_department_no_prepare_or_no_new_work() {
        let cases: Vec<Box<dyn Fn(&mut SalesServiceProductsActor, &mut StubPurchase)>> = vec![
            Box::new(|a, _| a.department_id = Some("dept-1".into())),
            Box::new(|a, _| a.inventory_prepare = false),
            Box::new(|_, p| p.access[2].new_work = false),
        ];
        for case in cases {
            let mut a = actor();
            let mut p = StubPurchase::ok();
            case(&mut a, &mut p);
            let backend = backend(
                Arc::new(StubSession::new(a)),
                Arc::new(p),
                Arc::new(StubFinance::one(finance(Some("THB")))),
                Arc::new(FakeTx::default()),
            );
            let view = list(&backend).await.expect("view");
            assert_eq!(view["available"], true);
            assert_eq!(view["canCreate"], false);
            assert!(view["unavailableReason"].is_null());
            assert_eq!(view["currency"], "THB");
        }
    }

    #[tokio::test]
    async fn failed_write_refresh_only_lowers_can_create() {
        let backend = backend(
            Arc::new(StubSession {
                write_ok: false,
                ..StubSession::new(actor())
            }),
            Arc::new(StubPurchase::ok()),
            Arc::new(StubFinance::one(finance(Some("THB")))),
            Arc::new(FakeTx::default()),
        );
        let view = list(&backend).await.expect("view");
        assert_eq!(view["available"], true);
        assert_eq!(view["canCreate"], false);
    }

    #[tokio::test]
    async fn finance_image_drift_is_changed_conflict() {
        let backend = backend(
            Arc::new(StubSession::new(actor())),
            Arc::new(StubPurchase::ok()),
            Arc::new(StubFinance {
                sources: Mutex::new(vec![
                    finance(Some("THB")),
                    SalesServiceProductFinance {
                        image: "fin-other".into(),
                        ..finance(Some("THB"))
                    },
                ]),
            }),
            Arc::new(FakeTx::default()),
        );
        let error = list(&backend).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "SALES_SERVICE_PRODUCT_SOURCE_CHANGED");
    }

    #[tokio::test]
    async fn authority_image_drift_is_changed_conflict() {
        let mut other = actor();
        other.role = "sales_rep".into();
        let backend = backend(
            Arc::new(StubSession::with_reads(actor(), vec![actor(), other])),
            Arc::new(StubPurchase::ok()),
            Arc::new(StubFinance::one(finance(Some("THB")))),
            Arc::new(FakeTx::default()),
        );
        let error = list(&backend).await.unwrap_err();
        assert_eq!(error.code, "SALES_SERVICE_PRODUCT_SOURCE_CHANGED");
    }

    #[tokio::test]
    async fn deny_session_and_fail_closed_backend_never_reach_the_transaction() {
        let backend = SalesServiceProductsBackend::fail_closed();
        let error = list(&backend).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(
            error.code,
            "COMMERCE_SALES_SERVICE_PRODUCTS_SESSION_REQUIRED"
        );
    }

    #[tokio::test]
    async fn create_delegates_with_actor_identity() {
        let (backend, tx) = happy();
        let body = json!({"itemType":"service","sku":"SVC-9","name":"New","price":"1.00"});
        let result = create(&backend, &body).await.expect("create");
        assert_eq!(result, json!({"id":"products-k1","version":1}));
        assert_eq!(*tx.create_calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn create_without_effective_finance_is_setup_required() {
        let tx = Arc::new(FakeTx::default());
        let backend = backend(
            Arc::new(StubSession::new(actor())),
            Arc::new(StubPurchase::ok()),
            Arc::new(StubFinance::one(finance(None))),
            tx.clone(),
        );
        let body = json!({"itemType":"service","sku":"SVC-9","name":"New","price":"1.00"});
        let error = create(&backend, &body).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "COMMERCE_SETUP_REQUIRED");
        assert_eq!(*tx.create_calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn create_from_department_assignment_is_forbidden() {
        let mut a = actor();
        a.department_id = Some("dept-1".into());
        let tx = Arc::new(FakeTx::default());
        let backend = backend(
            Arc::new(StubSession::new(a)),
            Arc::new(StubPurchase::ok()),
            Arc::new(StubFinance::one(finance(Some("THB")))),
            tx.clone(),
        );
        let body = json!({"itemType":"service","sku":"SVC-9","name":"New","price":"1.00"});
        let error = create(&backend, &body).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "SALES_SERVICE_SCOPE_REQUIRED");
        assert_eq!(*tx.create_calls.lock().unwrap(), 0);
    }

    async fn create_keyed(
        backend: &SalesServiceProductsBackend,
        body: &Value,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let headers = HeaderMap::new();
        let key = CommandKey::new(key).unwrap();
        backend
            .create(SalesServiceProductsHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                body: Some(body),
                key: Some(&key),
            })
            .await
    }

    async fn migrate(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
    }

    async fn serve_sales_service_products(
        backend: SalesServiceProductsBackend,
    ) -> std::net::SocketAddr {
        let router = crate::adapters::sales_service_products_http::commerce_sales_service_products_http_router(vec![
            crate::adapters::sales_service_products_http::SalesServiceProductsHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(backend),
            },
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    fn raw_post(key: &str, body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/commerce/sales-service-products HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: {key}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn raw_get() -> String {
        "GET /api/v1/holdings/acme/commerce/sales-service-products HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n".to_owned()
    }

    async fn raw_http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    async fn product_count(pool: &DatabasePool) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM commerce_products WHERE company_id=$1 AND id=$2",
        )
        .bind(COMPANY)
        .bind("products-key-0001")
        .fetch_one(pool.raw())
        .await
        .unwrap()
    }

    async fn receipt_count(pool: &DatabasePool) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id=$1 \
             AND operation='commerce.products.create'",
        )
        .bind("key-0001")
        .fetch_one(pool.raw())
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn p05_sales_02_03_grant_create_list_replay_on_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            eprintln!("skipping p05_sales_02_03 postgres: ERPX_TEST_ADMIN_URL absent");
            return;
        }
        fixture::with_database(2, |pool| async move {
            migrate(&pool).await;
            let body = json!({"itemType":"service","trackingMode":"none","sku":"SVC-9","name":"New service","unit":"each","price":"12.50","taxBps":700,"status":"active"});
            let denied_purchase = {
                let mut purchase = StubPurchase::ok();
                purchase.access[0].new_work = false;
                purchase
            };
            let denied_backend = SalesServiceProductsBackend::new(
                pool.clone(),
                Arc::new(StubSession::new(actor())),
                Arc::new(denied_purchase),
                Arc::new(StubFinance::one(finance(Some("THB")))),
            );
            let denied = create_keyed(&denied_backend, &body, "key-0001")
                .await
                .unwrap_err();
            assert_eq!(denied.kind, FailureKind::Unavailable);
            assert_eq!(denied.code, "COMMERCE_SALES_SERVICE_PRODUCTS_UNAVAILABLE");
            assert_eq!(product_count(&pool).await, 0);
            assert_eq!(receipt_count(&pool).await, 0);
            let granted_backend = SalesServiceProductsBackend::new(
                pool.clone(),
                Arc::new(StubSession::new(actor())),
                Arc::new(StubPurchase::ok()),
                Arc::new(StubFinance::one(finance(Some("THB")))),
            );
            let receipt = create_keyed(&granted_backend, &body, "key-0001")
                .await
                .expect("create after commerce grant");
            assert_eq!(receipt, json!({"id":"products-key-0001","version":1}));
            assert_eq!(product_count(&pool).await, 1);
            assert_eq!(receipt_count(&pool).await, 1);
            let view = list(&granted_backend).await.expect("list after create");
            assert_eq!(view["available"], true);
            assert_eq!(view["canCreate"], true);
            assert_eq!(view["products"].as_array().unwrap().len(), 1);
            assert_eq!(view["products"][0]["id"], "products-key-0001");
            assert_eq!(view["products"][0]["sku"], "SVC-9");
            assert_eq!(view["products"][0]["name"], "New service");
            assert_eq!(view["products"][0]["priceMinor"], 1250);
            assert_eq!(view["products"][0]["taxBps"], 700);
            assert_eq!(view["products"][0]["status"], "active");
            assert_eq!(view["products"][0]["version"], 1);
            let replay = create_keyed(&granted_backend, &body, "key-0001")
                .await
                .expect("replay same key");
            assert_eq!(replay, receipt);
            assert_eq!(product_count(&pool).await, 1);
            assert_eq!(receipt_count(&pool).await, 1);
            let view_after_replay = list(&granted_backend)
                .await
                .expect("list after replay");
            assert_eq!(view_after_replay["products"].as_array().unwrap().len(), 1);
            let mut changed_body = body.clone();
            changed_body["name"] = json!("Changed service");
            let conflict = create_keyed(&granted_backend, &changed_body, "key-0001")
                .await
                .unwrap_err();
            assert_eq!(conflict.kind, FailureKind::Conflict);
            assert_eq!(conflict.code, "SALES_SERVICE_PRODUCT_SOURCE_CHANGED");
            assert_eq!(product_count(&pool).await, 1);
            assert_eq!(receipt_count(&pool).await, 1);
        })
        .await;
    }

    #[tokio::test]
    async fn p05_sales_02_03_http_grant_create_list_replay_on_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            eprintln!("skipping p05_sales_02_03 http postgres: ERPX_TEST_ADMIN_URL absent");
            return;
        }
        fixture::with_database(2, |pool| async move {
            migrate(&pool).await;
            let body = r#"{"itemType":"service","trackingMode":"none","sku":"SVC-9","name":"New service","unit":"each","price":"12.50","taxBps":700,"status":"active"}"#;
            let denied_purchase = {
                let mut purchase = StubPurchase::ok();
                purchase.access[0].new_work = false;
                purchase
            };
            let denied_backend = SalesServiceProductsBackend::new(
                pool.clone(),
                Arc::new(StubSession::new(actor())),
                Arc::new(denied_purchase),
                Arc::new(StubFinance::one(finance(Some("THB")))),
            );
            let denied_addr = serve_sales_service_products(denied_backend).await;
            let (status, denied) = raw_http(denied_addr, raw_post("key-0001", body)).await;
            assert_eq!(status, 503, "{denied}");
            assert_eq!(denied["error"]["code"], "COMMERCE_SALES_SERVICE_PRODUCTS_UNAVAILABLE", "{denied}");
            assert_eq!(product_count(&pool).await, 0);
            assert_eq!(receipt_count(&pool).await, 0);
            let granted_backend = SalesServiceProductsBackend::new(
                pool.clone(),
                Arc::new(StubSession::new(actor())),
                Arc::new(StubPurchase::ok()),
                Arc::new(StubFinance::one(finance(Some("THB")))),
            );
            let addr = serve_sales_service_products(granted_backend).await;
            let (status, created) = raw_http(addr, raw_post("key-0001", body)).await;
            assert_eq!(status, 201, "{created}");
            assert_eq!(created, json!({"data":{"id":"products-key-0001","version":1}}));
            assert_eq!(product_count(&pool).await, 1);
            assert_eq!(receipt_count(&pool).await, 1);
            let (status, view) = raw_http(addr, raw_get()).await;
            assert_eq!(status, 200, "{view}");
            assert_eq!(view["data"]["products"].as_array().unwrap().len(), 1);
            assert_eq!(view["data"]["products"][0]["id"], "products-key-0001");
            assert_eq!(view["data"]["products"][0]["sku"], "SVC-9");
            let (status, replayed) = raw_http(addr, raw_post("key-0001", body)).await;
            assert_eq!(status, 201, "{replayed}");
            assert_eq!(replayed, created);
            assert_eq!(product_count(&pool).await, 1);
            assert_eq!(receipt_count(&pool).await, 1);
            let (status, view_after) = raw_http(addr, raw_get()).await;
            assert_eq!(status, 200, "{view_after}");
            assert_eq!(view_after["data"]["products"].as_array().unwrap().len(), 1);
            let mutated = body.replace("New service", "Changed service");
            let (status, conflict) = raw_http(addr, raw_post("key-0001", &mutated)).await;
            assert_eq!(status, 409, "{conflict}");
            assert_eq!(conflict["error"]["code"], "SALES_SERVICE_PRODUCT_SOURCE_CHANGED", "{conflict}");
            assert_eq!(product_count(&pool).await, 1);
            assert_eq!(receipt_count(&pool).await, 1);
        })
        .await;
    }
}
