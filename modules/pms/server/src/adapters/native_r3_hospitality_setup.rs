//! Native R3 HTTP ingress for `GET /hospitality/setup` (lane r15w30).
//!
//! Exact parity with the retained TS route
//! (`platform/workplace/.../hospitality/setup/route.ts`: `requireWorkContext`
//! -> `hospitalitySetup(actor, ?branch, ?property)` ->
//! `canonicalDestinationLinks({data})`, `Cache-Control: private, no-store`)
//! and the TS adapter wiring (`adapters/hospitality-setup.ts`: five
//! cross-owner facts + `pms_rd_hospitality_setup_properties` + `loadPms` on
//! the Holding write pool, `Date.now()` clock, `NODE_ENV` /
//! `ERPX_POS_ROOM_CHARGE_PILOT_ENABLED` env ports). Execution is delegated
//! to the existing owner stack in this crate — `hospitality_setup_router`
//! (exact Host/Holding target, first-value query, `{data}` envelope),
//! `SetupBackend` (resolver-minted actor, canonical-links wrap) and the
//! verbatim `SETUP_*_SQL` statements below — so no SQL is duplicated. The
//! resolver replaces `requireWorkContext`; composition binds it per
//! Holding (see REPORT mount snippet). GET only, no Origin check, exactly
//! as the TS handler.
pub use crate::adapters::hospitality_setup_backend::{SetupActorResolver, SetupBackend, SetupWrap};
use crate::adapters::hospitality_setup_http::{
    HospitalitySetupHttpBackend, HospitalitySetupHttpTarget, hospitality_setup_router,
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

pub use crate::adapters::hospitality_setup_backend::{
    SetupActorFacts, SetupActorFuture, mint_actor, setup_ports, setup_ports_with_now, system_now_ms,
};
pub use crate::adapters::hospitality_setup_facts_postgres::{
    HospitalityCommerceFacts, HospitalityFinanceFacts, HospitalityIdentityFacts,
    HospitalityOrganizationFacts, HospitalityPosFacts, PgHospitalitySetupFacts, SETUP_ACCOUNTS_SQL,
    SETUP_BRANCHES_SQL, SETUP_CHARTS_SQL, SETUP_COMMERCE_SQL, SETUP_COMPANY_NAME_SQL,
    SETUP_PERIODS_SQL, SETUP_PRODUCTS_SQL, SETUP_REGISTERS_SQL, SETUP_ROLES_SQL,
    SETUP_SETTINGS_SQL, SETUP_STOCK_SQL, SETUP_TABLES_SQL, SETUP_WAREHOUSES_SQL, today_bangkok,
};
pub use crate::adapters::hospitality_setup_http::{
    HospitalitySetupHttpFuture, HospitalitySetupHttpRequest, HospitalitySetupHttpState,
};
pub use crate::adapters::hospitality_setup_postgres::SETUP_PROPERTIES_SQL;
pub use crate::adapters::hospitality_setup_postgres::{
    PgPmsSetupRead, SETUP_HOTEL_PROPERTY_SQL, SETUP_HOTEL_RECORDS_SQL, UnavailableSetupFacts,
};
pub use crate::domain::native_r3_hospitality_setup::ROUTE_PATH;

/// One registered Holding target for the R3 router. Prefer
/// `over_pool` at composition time; `over_backend` accepts any backend
/// implementing the existing HTTP port (including `SetupBackend`).
pub struct HospitalitySetupR3Target {
    pub host: String,
    pub holding_slug: String,
    backend: Arc<dyn HospitalitySetupHttpBackend>,
}

impl HospitalitySetupR3Target {
    pub fn over_backend(
        host: impl Into<String>,
        holding_slug: impl Into<String>,
        backend: Arc<dyn HospitalitySetupHttpBackend>,
    ) -> Self {
        Self {
            host: host.into(),
            holding_slug: holding_slug.into(),
            backend,
        }
    }

    /// Production bind: PMS read + all 13 cross-owner facts on the Holding
    /// pool (`SetupBackend::new`), system-clock ports, no wrap.
    pub fn over_pool(
        host: impl Into<String>,
        holding_slug: impl Into<String>,
        pool: DatabasePool,
        resolver: Arc<dyn SetupActorResolver>,
    ) -> Self {
        Self::over_backend(
            host,
            holding_slug,
            Arc::new(SetupBackend::new(pool, resolver)),
        )
    }

    /// Production bind with the canonical-destination-links wrap (TS
    /// `canonicalDestinationLinks` on `{data}`, supplied by composition
    /// from work-projection; PMS has no destination-links domain).
    pub fn over_pool_wrapped(
        host: impl Into<String>,
        holding_slug: impl Into<String>,
        pool: DatabasePool,
        resolver: Arc<dyn SetupActorResolver>,
        wrap: Option<SetupWrap>,
    ) -> Self {
        let backend = SetupBackend::new(pool, resolver);
        let backend = match wrap {
            Some(wrap) => backend.with_wrap(wrap),
            None => backend,
        };
        Self::over_backend(host, holding_slug, Arc::new(backend))
    }

    fn into_http(self) -> HospitalitySetupHttpTarget {
        HospitalitySetupHttpTarget {
            host: self.host,
            holding_slug: self.holding_slug,
            backend: self.backend,
        }
    }
}

/// Owner-local R3 router on [`ROUTE_PATH`]. Config validation (empty
/// host, bad slug, duplicate target, no targets) fails closed with
/// `PMS_SETUP_REQUEST_INVALID`, delegated to the existing HTTP state.
pub fn hospitality_setup_r3_router(
    targets: Vec<HospitalitySetupR3Target>,
) -> Result<Router, BusinessError> {
    let targets = targets.into_iter().map(|t| t.into_http()).collect();
    hospitality_setup_router(targets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::hospitality_setup::permission_required;
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::Value;
    use std::sync::Mutex;

    struct Backend {
        seen: Arc<Mutex<Vec<(Option<String>, Option<String>)>>>,
        deny: bool,
    }

    impl HospitalitySetupHttpBackend for Backend {
        fn hospitality_setup<'a>(
            &'a self,
            request: HospitalitySetupHttpRequest<'a>,
        ) -> HospitalitySetupHttpFuture<'a, Value> {
            let seen = self.seen.clone();
            let branch = request.branch.clone();
            let property = request.property.clone();
            Box::pin(async move {
                seen.lock().unwrap().push((branch, property));
                if self.deny {
                    return Err(permission_required());
                }
                Ok(serde_json::json!({"ready": true, "companyId": "company-1"}))
            })
        }
    }

    const HOST: &str = "acme.example.test";

    fn target(
        seen: Arc<Mutex<Vec<(Option<String>, Option<String>)>>>,
        deny: bool,
    ) -> HospitalitySetupR3Target {
        HospitalitySetupR3Target::over_backend(HOST, "acme", Arc::new(Backend { seen, deny }))
    }

    #[test]
    fn config_fails_closed_on_empty_bad_and_duplicate_targets() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let err = hospitality_setup_r3_router(vec![]).unwrap_err();
        assert_eq!(err.code, "PMS_SETUP_REQUEST_INVALID");
        let err = hospitality_setup_r3_router(vec![HospitalitySetupR3Target::over_backend(
            HOST,
            "Bad Slug!",
            Arc::new(Backend {
                seen: seen.clone(),
                deny: false,
            }),
        )])
        .unwrap_err();
        assert_eq!(err.code, "PMS_SETUP_REQUEST_INVALID");
        let err =
            hospitality_setup_r3_router(vec![target(seen.clone(), false), target(seen, false)])
                .unwrap_err();
        assert_eq!(err.code, "PMS_SETUP_REQUEST_INVALID");
    }

    async fn serve_probe(
        seen: Arc<Mutex<Vec<(Option<String>, Option<String>)>>>,
        deny: bool,
    ) -> (u16, tokio::task::JoinHandle<()>) {
        let router = hospitality_setup_r3_router(vec![target(seen, deny)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr.port(), server)
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        let cache = head
            .lines()
            .find(|line| line.to_ascii_lowercase().starts_with("cache-control:"))
            .map(|line| line.split_once(':').unwrap().1.trim().to_owned())
            .unwrap_or_default();
        (
            status,
            cache,
            serde_json::from_str(body).unwrap_or(Value::Null),
        )
    }

    fn request(host: &str, query: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/hospitality/setup{query} HTTP/1.1\r\n\
             Host: {host}\r\n\
             Accept: application/json\r\n\
             Connection: close\r\n\r\n"
        )
    }

    #[tokio::test]
    async fn r3_envelope_cache_and_first_query_values() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(seen.clone(), false).await;
        let (status, cache, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request(HOST, "?branch=branch-1&branch=other&property=hotel-1"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(cache, "private, no-store");
        assert_eq!(body["data"]["ready"], true);
        assert_eq!(
            *seen.lock().unwrap(),
            vec![(Some("branch-1".to_owned()), Some("hotel-1".to_owned()))]
        );
    }

    #[tokio::test]
    async fn r3_wrong_host_404_and_permission_403() {
        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new())), false).await;
        let (status, _, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request("attacker.example.test", ""),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");

        let (port, server) = serve_probe(Arc::new(Mutex::new(Vec::new())), true).await;
        let (status, _, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request(HOST, ""),
        )
        .await;
        server.abort();
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "PERMISSION_REQUIRED");
        assert_eq!(
            body["error"]["message"],
            "Hotel, restaurant or Finance setup access is required."
        );
    }

    #[test]
    fn sql_consts_reexported_verbatim() {
        assert_eq!(
            SETUP_PROPERTIES_SQL,
            "SELECT id,name,state,business_date FROM pms_properties WHERE company_id=$1 AND branch_id=$2 ORDER BY name"
        );
        assert!(
            SETUP_BRANCHES_SQL.starts_with("SELECT id,display_name name FROM organization_nodes")
        );
        assert!(SETUP_ROLES_SQL.contains("FROM assignments"));
        assert!(SETUP_PERIODS_SQL.contains("FROM finance_periods"));
    }
}
