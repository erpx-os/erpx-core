//! Owner-local [`InventoryTransferOptionsHttpBackend`] for the
//! transfer-options router.
//!
//! Composition supplies the account-proof-to-actor projection port,
//! the purchase-access port, the enforcement mode, a clock and the
//! Holding pool; this adapter owns only the sequencing: project the
//! actor (fail closed while unbound), require the pool, then run
//! [`read_transfer_options_pg`] on one Holding unit connection with
//! the in-crate [`PgTransferOptionsReadPort`] wired by default.
//!
//! Binding map for the lead mount:
//! - `actors`: verifies the account proof and Holding scope from the
//!   transported headers and projects the authorized work context
//!   onto [`TransferOptionsActor`]. Default: fail closed.
//! - `facts`: the Commercial purchase-access reader behind
//!   [`InventoryPurchaseAccessPort`]. Default: fail closed.
//! - `options`: Commerce warehouses/stock reader; [`Self::new`]
//!   wires [`PgTransferOptionsReadPort`], [`Self::with_read_port`]
//!   accepts an explicit port (tests bind the unavailable port).
//! - `mode`: composition-resolved `InventoryEnforcementMode`.
//! - `clock`: purchase-fact instant; [`SystemTransferOptionsClock`]
//!   is the wall-clock default.

use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryPurchaseAccessPort, InventoryPurchasedAccess,
};
use crate::adapters::native_transfer_options::application::{
    TransferOptionsActor, TransferOptionsReadPort, UnavailableTransferOptionsReadPort,
    read_transfer_options_pg,
};
use crate::adapters::native_transfer_options::domain::unavailable;
use crate::adapters::native_transfer_options::http::{
    InventoryTransferOptionsHttpBackend, TransferOptionsHttpFuture, TransferOptionsHttpRequest,
    TransferOptionsTarget,
};
use crate::adapters::native_transfer_options::postgres::PgTransferOptionsReadPort;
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

pub type TransferOptionsActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<TransferOptionsActor, BusinessError>> + Send + 'a>>;

/// Account-proof-to-actor projection port. Implementations verify
/// the account proof and Holding scope for `(host, holding_slug)`
/// from the transported headers and project the authorized work
/// context onto [`TransferOptionsActor`]; no actor is ever invented
/// by a default.
pub trait TransferOptionsActorPort: Send + Sync {
    fn actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> TransferOptionsActorFuture<'a>;
}

/// Fail-closed actor port: the pre-mount default.
pub struct UnavailableTransferOptionsActorPort;

impl TransferOptionsActorPort for UnavailableTransferOptionsActorPort {
    fn actor<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> TransferOptionsActorFuture<'a> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed purchase-access port used when composition has not
/// bound the Commercial catalogue reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableTransferOptionsPurchasePort;

impl InventoryPurchaseAccessPort for UnavailableTransferOptionsPurchasePort {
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
pub struct SystemTransferOptionsClock;

impl Clock for SystemTransferOptionsClock {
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

/// Owner-local transfer-options backend. Compose with [`Self::new`]
/// (wires [`PgTransferOptionsReadPort`]) or [`Self::fail_closed`]
/// until the lead binds the Holding pool and ports.
pub struct LocalTransferOptionsBackend {
    pool: Option<DatabasePool>,
    actors: Arc<dyn TransferOptionsActorPort>,
    facts: Arc<dyn InventoryPurchaseAccessPort>,
    options: Arc<dyn TransferOptionsReadPort>,
    mode: InventoryEnforcementMode,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl LocalTransferOptionsBackend {
    pub fn new(
        pool: DatabasePool,
        actors: Arc<dyn TransferOptionsActorPort>,
        facts: Arc<dyn InventoryPurchaseAccessPort>,
        mode: InventoryEnforcementMode,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self::with_read_port(
            pool,
            actors,
            facts,
            Arc::new(PgTransferOptionsReadPort::new()),
            mode,
            clock,
        )
    }

    pub fn with_read_port(
        pool: DatabasePool,
        actors: Arc<dyn TransferOptionsActorPort>,
        facts: Arc<dyn InventoryPurchaseAccessPort>,
        options: Arc<dyn TransferOptionsReadPort>,
        mode: InventoryEnforcementMode,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            pool: Some(pool),
            actors,
            facts,
            options,
            mode,
            clock,
        }
    }

    /// No pool and every port unavailable: the actor projection
    /// fails closed before any row is read.
    pub fn fail_closed() -> Self {
        Self {
            pool: None,
            actors: Arc::new(UnavailableTransferOptionsActorPort),
            facts: Arc::new(UnavailableTransferOptionsPurchasePort),
            options: Arc::new(UnavailableTransferOptionsReadPort),
            mode: InventoryEnforcementMode::Enforced,
            clock: Arc::new(SystemTransferOptionsClock),
        }
    }

    /// Router target constructor for the lead mount:
    /// `router(vec![backend.into_target(host, slug)])`.
    pub fn into_target(
        self: Arc<Self>,
        host: impl Into<String>,
        holding_slug: impl Into<String>,
    ) -> TransferOptionsTarget {
        TransferOptionsTarget::new(host, holding_slug, self)
    }
}

impl TransferOptionsTarget {
    /// Exact registered Holding target wrapping one backend.
    pub fn new(
        host: impl Into<String>,
        holding_slug: impl Into<String>,
        backend: Arc<dyn InventoryTransferOptionsHttpBackend>,
    ) -> Self {
        Self {
            host: host.into(),
            holding_slug: holding_slug.into(),
            backend,
        }
    }
}

impl InventoryTransferOptionsHttpBackend for LocalTransferOptionsBackend {
    fn options<'a>(
        &'a self,
        request: &'a TransferOptionsHttpRequest<'a>,
    ) -> TransferOptionsHttpFuture<'a> {
        Box::pin(async move {
            let actor = self
                .actors
                .actor(request.headers, request.host, request.holding_slug)
                .await?;
            let pool = self.pool.clone().ok_or_else(unavailable)?;
            let now = self.clock.now();
            let facts = self.facts.clone();
            let options = self.options.clone();
            let mode = self.mode;
            PgUnitOfWork::new(pool)
                .run_once(TransactionOptions::default(), move |connection| {
                    let facts = facts.clone();
                    let options = options.clone();
                    Box::pin(async move {
                        read_transfer_options_pg(
                            connection,
                            &actor,
                            mode,
                            now,
                            facts.as_ref(),
                            options.as_ref(),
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
    use crate::adapters::native_transfer_options::http::router;
    use erpx_platform_runtime_server::public::http_support::serve;
    use erpx_platform_shared_server::public::FailureKind;
    use std::net::SocketAddr;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";
    const PATH: &str = "/api/v1/holdings/acme/stock-transfers/options";

    struct FixedClock(i64);

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    struct GrantingActors;

    impl TransferOptionsActorPort for GrantingActors {
        fn actor<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _holding_slug: &'a str,
        ) -> TransferOptionsActorFuture<'a> {
            Box::pin(async {
                Ok(TransferOptionsActor {
                    user_id: "warehouse-a".into(),
                    assignment_id: "assignment-a".into(),
                    role: "inventory".into(),
                    company_id: "company-1".into(),
                    branch_id: Some("branch-1".into()),
                    department_id: None,
                    has_inventory_prepare: true,
                    has_inventory_read: true,
                })
            })
        }
    }

    fn backend_with_granting_actor() -> LocalTransferOptionsBackend {
        LocalTransferOptionsBackend {
            pool: None,
            actors: Arc::new(GrantingActors),
            facts: Arc::new(UnavailableTransferOptionsPurchasePort),
            options: Arc::new(PgTransferOptionsReadPort::new()),
            mode: InventoryEnforcementMode::Enforced,
            clock: Arc::new(FixedClock(10)),
        }
    }

    fn request(headers: &HeaderMap) -> TransferOptionsHttpRequest<'_> {
        TransferOptionsHttpRequest {
            host: HOST,
            holding_slug: "acme",
            headers,
        }
    }

    #[tokio::test]
    async fn unavailable_actor_port_fails_closed() {
        let headers = HeaderMap::new();
        let error = UnavailableTransferOptionsActorPort
            .actor(&headers, HOST, "acme")
            .await
            .expect_err("unbound actor port must fail closed");
        assert_eq!(error.code, "INVENTORY_TRANSFER_OPTIONS_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn unavailable_purchase_port_satisfies_trait_and_fails_closed_shape() {
        let port: Arc<dyn InventoryPurchaseAccessPort> =
            Arc::new(UnavailableTransferOptionsPurchasePort);
        let _port: &dyn InventoryPurchaseAccessPort = port.as_ref();
        let read_port: Arc<dyn TransferOptionsReadPort> =
            Arc::new(UnavailableTransferOptionsReadPort);
        let _read_port: &dyn TransferOptionsReadPort = read_port.as_ref();
    }

    #[tokio::test]
    async fn fail_closed_backend_rejects_at_actor_before_pool() {
        let headers = HeaderMap::new();
        let error = LocalTransferOptionsBackend::fail_closed()
            .options(&request(&headers))
            .await
            .expect_err("fail-closed backend must deny");
        assert_eq!(error.code, "INVENTORY_TRANSFER_OPTIONS_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn granting_actor_without_pool_fails_closed_at_pool_gate() {
        let headers = HeaderMap::new();
        let error = backend_with_granting_actor()
            .options(&request(&headers))
            .await
            .expect_err("missing pool must fail closed after actor projection");
        assert_eq!(error.code, "INVENTORY_TRANSFER_OPTIONS_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn target_constructors_queue_for_router() {
        let backend = Arc::new(LocalTransferOptionsBackend::fail_closed());
        let target = backend.clone().into_target(HOST, "acme");
        assert_eq!(target.host, HOST);
        assert_eq!(target.holding_slug, "acme");
        assert!(router(vec![target]).is_ok());

        let direct = TransferOptionsTarget::new(
            HOST,
            "acme",
            backend as Arc<dyn InventoryTransferOptionsHttpBackend>,
        );
        assert!(router(vec![direct]).is_ok());
    }

    #[tokio::test]
    async fn router_surfaces_fail_closed_backend_as_503_envelope() {
        let backend = Arc::new(LocalTransferOptionsBackend::fail_closed());
        let target = backend.into_target(HOST, "acme");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let addr: SocketAddr = listener.local_addr().expect("address");
        tokio::spawn(async move {
            let _ = serve(listener, router(vec![target]).expect("router")).await;
        });
        let raw = format!("GET {PATH} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n");
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        assert!(text.starts_with("HTTP/1.1 503"), "{text}");
        let (_head, body) = text.split_once("\r\n\r\n").expect("body split");
        let json: serde_json::Value = serde_json::from_str(body).expect("json body");
        assert_eq!(
            json,
            serde_json::json!({"error": {
                "code": "INVENTORY_TRANSFER_OPTIONS_UNAVAILABLE",
                "message": "The native Inventory transfer-options reader is unavailable.",
            }})
        );
    }
}
