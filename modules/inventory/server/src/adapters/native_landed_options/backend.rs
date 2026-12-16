//! Owner-local [`InventoryLandedOptionsHttpBackend`] for the
//! landed-cost options / for-order router.
//!
//! Composition supplies the account-proof-to-actor projection port,
//! the purchase-access port, the enforcement mode, a clock and the
//! Holding pool; this adapter owns only the sequencing: project the
//! actor (fail closed while unbound), require the pool, then run
//! [`read_landed_cost_options_pg`] /
//! [`read_landed_costs_for_order_pg`] on one Holding unit connection
//! with the in-crate [`PgLandedOptionsFinancePort`] wired by default.
//!
//! Binding map for the lead mount:
//! - `actors`: verifies the account proof and Holding scope from the
//!   transported headers and projects the authorized work context
//!   onto [`LandedOptionsActor`]. Default: fail closed.
//! - `facts`: the Commercial purchase-access reader behind
//!   [`InventoryPurchaseAccessPort`]. Default: fail closed.
//! - `finance`: Finance posted-receipt / credit-accounts reader;
//!   [`Self::new`] wires [`PgLandedOptionsFinancePort`],
//!   [`Self::with_finance_port`] accepts an explicit port (tests
//!   bind the unavailable port).
//! - `mode`: composition-resolved `InventoryEnforcementMode`.
//! - `clock`: purchase-fact instant; [`SystemLandedOptionsClock`]
//!   is the wall-clock default.

use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryPurchaseAccessPort, InventoryPurchasedAccess,
};
use crate::adapters::native_landed_options::application::{
    LandedOptionsActor, LandedOptionsFinancePort, UnavailableLandedOptionsFinancePort,
    read_landed_cost_options_pg, read_landed_costs_for_order_pg,
};
use crate::adapters::native_landed_options::domain::unavailable;
use crate::adapters::native_landed_options::http::{
    InventoryLandedOptionsHttpBackend, LandedForOrderHttpFuture, LandedForOrderHttpRequest,
    LandedOptionsHttpFuture, LandedOptionsHttpRequest, LandedOptionsTarget,
};
use crate::adapters::native_landed_options::postgres::PgLandedOptionsFinancePort;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, TimestampMillis};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub type LandedOptionsActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<LandedOptionsActor, BusinessError>> + Send + 'a>>;

/// Account-proof-to-actor projection port. Implementations verify
/// the account proof and Holding scope for `(host, holding_slug)`
/// from the transported headers and project the authorized work
/// context onto [`LandedOptionsActor`]; no actor is ever invented
/// by a default.
pub trait LandedOptionsActorPort: Send + Sync {
    fn actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> LandedOptionsActorFuture<'a>;
}

/// Fail-closed actor port: the pre-mount default.
pub struct UnavailableLandedOptionsActorPort;

impl LandedOptionsActorPort for UnavailableLandedOptionsActorPort {
    fn actor<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> LandedOptionsActorFuture<'a> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed purchase-access port used when composition has not
/// bound the Commercial catalogue reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableLandedOptionsPurchasePort;

impl InventoryPurchaseAccessPort for UnavailableLandedOptionsPurchasePort {
    fn purchased_accesses<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        _capabilities: &'a [&'a str],
        _mode: InventoryEnforcementMode,
        _now: TimestampMillis,
    ) -> erpx_platform_runtime_server::public::postgres::PgWorkFuture<
        'a,
        BTreeMap<String, InventoryPurchasedAccess>,
        BusinessError,
    > {
        Box::pin(async { Err(unavailable().into()) })
    }
}

/// Wall clock for composition that has no clock port of its own.
pub struct SystemLandedOptionsClock;

impl Clock for SystemLandedOptionsClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_millis() as i64)
                .unwrap_or(0),
        )
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Owner-local landed-cost options backend. Compose with
/// [`Self::new`] (wires [`PgLandedOptionsFinancePort`]) or
/// [`Self::fail_closed`] until the lead binds the Holding pool
/// and ports.
pub struct LocalLandedOptionsBackend {
    pool: Option<DatabasePool>,
    actors: Arc<dyn LandedOptionsActorPort>,
    facts: Arc<dyn InventoryPurchaseAccessPort>,
    finance: Arc<dyn LandedOptionsFinancePort>,
    mode: InventoryEnforcementMode,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl LocalLandedOptionsBackend {
    pub fn new(
        pool: DatabasePool,
        actors: Arc<dyn LandedOptionsActorPort>,
        facts: Arc<dyn InventoryPurchaseAccessPort>,
        mode: InventoryEnforcementMode,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self::with_finance_port(
            pool,
            actors,
            facts,
            Arc::new(PgLandedOptionsFinancePort::new()),
            mode,
            clock,
        )
    }

    pub fn with_finance_port(
        pool: DatabasePool,
        actors: Arc<dyn LandedOptionsActorPort>,
        facts: Arc<dyn InventoryPurchaseAccessPort>,
        finance: Arc<dyn LandedOptionsFinancePort>,
        mode: InventoryEnforcementMode,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            pool: Some(pool),
            actors,
            facts,
            finance,
            mode,
            clock,
        }
    }

    /// No pool and every port unavailable: the actor projection
    /// fails closed before any row is read.
    pub fn fail_closed() -> Self {
        Self {
            pool: None,
            actors: Arc::new(UnavailableLandedOptionsActorPort),
            facts: Arc::new(UnavailableLandedOptionsPurchasePort),
            finance: Arc::new(UnavailableLandedOptionsFinancePort),
            mode: InventoryEnforcementMode::Enforced,
            clock: Arc::new(SystemLandedOptionsClock),
        }
    }

    /// Router target constructor for the lead mount:
    /// `router(vec![backend.into_target(host, slug)])`.
    pub fn into_target(
        self: Arc<Self>,
        host: impl Into<String>,
        holding_slug: impl Into<String>,
    ) -> LandedOptionsTarget {
        LandedOptionsTarget::new(host, holding_slug, self)
    }
}

impl LandedOptionsTarget {
    /// Exact registered Holding target wrapping one backend.
    pub fn new(
        host: impl Into<String>,
        holding_slug: impl Into<String>,
        backend: Arc<dyn InventoryLandedOptionsHttpBackend>,
    ) -> Self {
        Self {
            host: host.into(),
            holding_slug: holding_slug.into(),
            backend,
        }
    }
}

impl InventoryLandedOptionsHttpBackend for LocalLandedOptionsBackend {
    fn options<'a>(
        &'a self,
        request: &'a LandedOptionsHttpRequest<'a>,
    ) -> LandedOptionsHttpFuture<'a> {
        Box::pin(async move {
            let actor = self
                .actors
                .actor(request.headers, request.host, request.holding_slug)
                .await?;
            let pool = self.pool.clone().ok_or_else(unavailable)?;
            let now = self.clock.now();
            let facts = self.facts.clone();
            let finance = self.finance.clone();
            let mode = self.mode;
            let fulfillment_id = request.fulfillment_id.to_owned();
            PgUnitOfWork::new(pool)
                .run_once(TransactionOptions::default(), move |connection| {
                    let facts = facts.clone();
                    let finance = finance.clone();
                    let fulfillment_id = fulfillment_id.clone();
                    Box::pin(async move {
                        read_landed_cost_options_pg(
                            connection,
                            &actor,
                            &fulfillment_id,
                            mode,
                            now,
                            facts.as_ref(),
                            finance.as_ref(),
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn for_order<'a>(
        &'a self,
        request: &'a LandedForOrderHttpRequest<'a>,
    ) -> LandedForOrderHttpFuture<'a> {
        Box::pin(async move {
            let actor = self
                .actors
                .actor(request.headers, request.host, request.holding_slug)
                .await?;
            let pool = self.pool.clone().ok_or_else(unavailable)?;
            let now = self.clock.now();
            let facts = self.facts.clone();
            let mode = self.mode;
            let order_id = request.order_id.to_owned();
            PgUnitOfWork::new(pool)
                .run_once(TransactionOptions::default(), move |connection| {
                    let facts = facts.clone();
                    let order_id = order_id.clone();
                    Box::pin(async move {
                        read_landed_costs_for_order_pg(
                            connection,
                            &actor,
                            &order_id,
                            mode,
                            now,
                            facts.as_ref(),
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
    use crate::adapters::native_landed_options::http::router;
    use erpx_platform_runtime_server::public::http_support::serve;
    use erpx_platform_shared_server::public::FailureKind;
    use std::net::SocketAddr;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";
    const OPTIONS: &str = "/api/v1/holdings/acme/landed-costs/options/fulfillment-1";
    const FOR_ORDER: &str = "/api/v1/holdings/acme/landed-costs/for-order/order-1";

    struct FixedClock(i64);

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    struct GrantingActors;

    impl LandedOptionsActorPort for GrantingActors {
        fn actor<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _holding_slug: &'a str,
        ) -> LandedOptionsActorFuture<'a> {
            Box::pin(async {
                Ok(LandedOptionsActor {
                    user_id: "finance-a".into(),
                    assignment_id: "assignment-a".into(),
                    role: "finance".into(),
                    company_id: "company-1".into(),
                    branch_id: None,
                    department_id: None,
                    has_finance_write: true,
                    has_finance_read: true,
                })
            })
        }
    }

    fn backend_with_granting_actor() -> LocalLandedOptionsBackend {
        LocalLandedOptionsBackend {
            pool: None,
            actors: Arc::new(GrantingActors),
            facts: Arc::new(UnavailableLandedOptionsPurchasePort),
            finance: Arc::new(PgLandedOptionsFinancePort::new()),
            mode: InventoryEnforcementMode::Enforced,
            clock: Arc::new(FixedClock(10)),
        }
    }

    #[tokio::test]
    async fn unavailable_actor_port_fails_closed() {
        let headers = HeaderMap::new();
        let error = UnavailableLandedOptionsActorPort
            .actor(&headers, HOST, "acme")
            .await
            .expect_err("unbound actor port must fail closed");
        assert_eq!(error.code, "INVENTORY_LANDED_OPTIONS_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn unavailable_purchase_and_finance_ports_satisfy_traits() {
        let port: Arc<dyn InventoryPurchaseAccessPort> =
            Arc::new(UnavailableLandedOptionsPurchasePort);
        let _port: &dyn InventoryPurchaseAccessPort = port.as_ref();
        let finance: Arc<dyn LandedOptionsFinancePort> =
            Arc::new(UnavailableLandedOptionsFinancePort);
        let _finance: &dyn LandedOptionsFinancePort = finance.as_ref();
    }

    #[tokio::test]
    async fn fail_closed_backend_rejects_both_routes_at_actor() {
        let headers = HeaderMap::new();
        let backend = LocalLandedOptionsBackend::fail_closed();
        let error = backend
            .options(&LandedOptionsHttpRequest {
                host: HOST,
                holding_slug: "acme",
                headers: &headers,
                fulfillment_id: "fulfillment-1",
            })
            .await
            .expect_err("fail-closed backend must deny options");
        assert_eq!(error.code, "INVENTORY_LANDED_OPTIONS_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);

        let error = backend
            .for_order(&LandedForOrderHttpRequest {
                host: HOST,
                holding_slug: "acme",
                headers: &headers,
                order_id: "order-1",
            })
            .await
            .expect_err("fail-closed backend must deny for-order");
        assert_eq!(error.code, "INVENTORY_LANDED_OPTIONS_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn granting_actor_without_pool_fails_closed_at_pool_gate() {
        let headers = HeaderMap::new();
        let backend = backend_with_granting_actor();
        let error = backend
            .options(&LandedOptionsHttpRequest {
                host: HOST,
                holding_slug: "acme",
                headers: &headers,
                fulfillment_id: "fulfillment-1",
            })
            .await
            .expect_err("missing pool must fail closed after actor projection");
        assert_eq!(error.code, "INVENTORY_LANDED_OPTIONS_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);

        let error = backend
            .for_order(&LandedForOrderHttpRequest {
                host: HOST,
                holding_slug: "acme",
                headers: &headers,
                order_id: "order-1",
            })
            .await
            .expect_err("missing pool must fail closed after actor projection");
        assert_eq!(error.code, "INVENTORY_LANDED_OPTIONS_UNAVAILABLE");
    }

    #[test]
    fn target_constructors_queue_for_router() {
        let backend = Arc::new(LocalLandedOptionsBackend::fail_closed());
        let target = backend.clone().into_target(HOST, "acme");
        assert_eq!(target.host, HOST);
        assert_eq!(target.holding_slug, "acme");
        assert!(router(vec![target]).is_ok());

        let direct = LandedOptionsTarget::new(
            HOST,
            "acme",
            backend as Arc<dyn InventoryLandedOptionsHttpBackend>,
        );
        assert!(router(vec![direct]).is_ok());
    }

    #[tokio::test]
    async fn router_surfaces_fail_closed_backend_as_503_envelope() {
        let backend = Arc::new(LocalLandedOptionsBackend::fail_closed());
        let target = backend.into_target(HOST, "acme");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let addr: SocketAddr = listener.local_addr().expect("address");
        tokio::spawn(async move {
            let _ = serve(listener, router(vec![target]).expect("router")).await;
        });
        for path in [OPTIONS, FOR_ORDER] {
            let raw = format!("GET {path} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n");
            let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
            stream.write_all(raw.as_bytes()).await.expect("write");
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.expect("read");
            let text = String::from_utf8_lossy(&bytes).to_string();
            assert!(text.starts_with("HTTP/1.1 503"), "{path}: {text}");
            let (_head, body) = text.split_once("\r\n\r\n").expect("body split");
            let json: serde_json::Value = serde_json::from_str(body).expect("json body");
            assert_eq!(
                json,
                serde_json::json!({"error": {
                    "code": "INVENTORY_LANDED_OPTIONS_UNAVAILABLE",
                    "message": "The native Inventory landed-cost options reader is unavailable.",
                }})
            );
        }
    }
}
