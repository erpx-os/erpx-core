use crate::adapters::identities_http::{
    CrmIdentitiesHttpBackend, CrmIdentitiesHttpFuture, CrmIdentitiesHttpResponse,
    CrmIdentitiesReadRequest,
};
use crate::adapters::identities_postgres::PgCrmIdentities;
use crate::application::identities::crm_identities;
use crate::domain::identities::CrmIdentitiesActor;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::json;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

fn backend_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_IDENTITIES_BACKEND_UNAVAILABLE",
        "The native CRM identities backend is unavailable.",
    )
}

fn session_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_IDENTITIES_SESSION_UNAVAILABLE",
        "The native CRM identities session is unavailable.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => backend_unavailable(),
    }
}

fn now_millis() -> TimestampMillis {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0);
    TimestampMillis::new(millis)
}

pub trait CrmIdentitiesSessionPort: Send + Sync {
    fn actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> CrmIdentitiesHttpFuture<'a, CrmIdentitiesActor>;
}

pub struct FailClosedCrmIdentitiesSessionPort;

impl CrmIdentitiesSessionPort for FailClosedCrmIdentitiesSessionPort {
    fn actor<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> CrmIdentitiesHttpFuture<'a, CrmIdentitiesActor> {
        Box::pin(async { Err(session_unavailable()) })
    }
}

pub struct CrmIdentitiesBackend {
    session: Arc<dyn CrmIdentitiesSessionPort>,
    unit_of_work: Option<PgUnitOfWork>,
    clock: Arc<dyn Fn() -> TimestampMillis + Send + Sync>,
}

impl CrmIdentitiesBackend {
    pub fn new(pool: DatabasePool, session: Arc<dyn CrmIdentitiesSessionPort>) -> Self {
        Self {
            session,
            unit_of_work: Some(PgUnitOfWork::new(pool)),
            clock: Arc::new(now_millis),
        }
    }

    pub fn fail_closed() -> Self {
        Self {
            session: Arc::new(FailClosedCrmIdentitiesSessionPort),
            unit_of_work: None,
            clock: Arc::new(now_millis),
        }
    }

    pub fn with_clock(mut self, clock: Arc<dyn Fn() -> TimestampMillis + Send + Sync>) -> Self {
        self.clock = clock;
        self
    }

    fn now(&self) -> TimestampMillis {
        (self.clock)()
    }
}

impl CrmIdentitiesHttpBackend for CrmIdentitiesBackend {
    fn read<'a>(
        &'a self,
        request: CrmIdentitiesReadRequest<'a>,
    ) -> CrmIdentitiesHttpFuture<'a, CrmIdentitiesHttpResponse> {
        Box::pin(async move {
            let actor = self
                .session
                .actor(request.headers, request.host, request.holding_slug)
                .await?;
            let now = self.now();
            actor.require_identities(now)?;
            let unit = self
                .unit_of_work
                .as_ref()
                .ok_or_else(backend_unavailable)?
                .clone();
            let company_id = actor.company_id.clone();
            let view = unit
                .run_once(TransactionOptions::default(), move |connection| {
                    Box::pin(async move {
                        let mut repository = PgCrmIdentities::new(connection);
                        crm_identities(&actor, &mut repository, now).await
                    })
                })
                .await
                .map_err(persistence)?;
            Ok(CrmIdentitiesHttpResponse {
                data: serde_json::to_value(&view).map_err(|_| backend_unavailable())?,
                context: json!({"companyId": company_id.as_str()}),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PersistenceError, PoolLimits, connect_pool_lazy,
    };
    use erpx_platform_shared_server::public::CompanyId;
    use std::sync::Mutex;
    use std::time::Duration;

    const NOW: i64 = 100;

    fn actor() -> CrmIdentitiesActor {
        CrmIdentitiesActor {
            user_id: "user-1".to_owned(),
            company_id: CompanyId::new("company").expect("company"),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("dept-1".to_owned()),
            permissions: vec![
                "commerce.read".to_owned(),
                "commerce.sales".to_owned(),
                "commerce.approve".to_owned(),
                "pms.read".to_owned(),
            ],
            modules: vec!["crm".to_owned()],
            crm_purchased: true,
            hotel_history: true,
            filtered: true,
            expires_at: 500,
        }
    }

    fn pool() -> DatabasePool {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(async {
                let config = DatabaseConfig::from_url("postgres://unused.invalid/erpx").unwrap();
                connect_pool_lazy(
                    &config,
                    PoolLimits {
                        max_connections: 1,
                        acquire_timeout: Duration::from_secs(1),
                    },
                )
                .unwrap()
            })
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    struct FakeSession {
        result: Result<CrmIdentitiesActor, BusinessError>,
        calls: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl CrmIdentitiesSessionPort for FakeSession {
        fn actor<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            host: &'a str,
            holding_slug: &'a str,
        ) -> CrmIdentitiesHttpFuture<'a, CrmIdentitiesActor> {
            self.calls
                .lock()
                .expect("calls")
                .push((host.to_owned(), holding_slug.to_owned()));
            let result = self.result.clone().map_err(|error| error);
            Box::pin(async move { result })
        }
    }

    fn read_request<'a>(headers: &'a HeaderMap) -> CrmIdentitiesReadRequest<'a> {
        CrmIdentitiesReadRequest {
            host: "acme.jesadakorn.com",
            holding_slug: "acme",
            headers,
        }
    }

    fn backend(session: FakeSession) -> CrmIdentitiesBackend {
        CrmIdentitiesBackend::new(pool(), Arc::new(session))
            .with_clock(Arc::new(|| TimestampMillis::new(NOW)))
    }

    fn read_code(backend: &CrmIdentitiesBackend) -> String {
        let headers = HeaderMap::new();
        block_on(backend.read(read_request(&headers)))
            .expect_err("read must fail")
            .code
            .to_owned()
    }

    #[test]
    fn fail_closed_backend_denies_before_work() {
        let backend = CrmIdentitiesBackend::fail_closed();
        assert_eq!(
            read_code(&backend),
            "CRM_IDENTITIES_SESSION_UNAVAILABLE"
        );
    }

    #[test]
    fn session_error_propagates_before_persistence() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let session = FakeSession {
            result: Err(BusinessError::new(
                FailureKind::Unauthenticated,
                "CRM_IDENTITIES_SESSION_TEST",
                "Fixture session refusal.",
            )),
            calls: calls.clone(),
        };
        assert_eq!(read_code(&backend(session)), "CRM_IDENTITIES_SESSION_TEST");
        assert_eq!(
            calls.lock().expect("calls").as_slice(),
            [("acme.jesadakorn.com".to_owned(), "acme".to_owned())]
        );
    }

    #[test]
    fn session_receives_exact_tenant_target_and_access_gate_fails_first() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let mut denied = actor();
        denied.permissions.clear();
        let session = FakeSession {
            result: Ok(denied),
            calls: calls.clone(),
        };
        assert_eq!(read_code(&backend(session)), "CRM_PERMISSION_REQUIRED");
        assert_eq!(
            calls.lock().expect("calls").as_slice(),
            [("acme.jesadakorn.com".to_owned(), "acme".to_owned())]
        );
    }

    #[test]
    fn expired_actor_fails_before_persistence() {
        let session = FakeSession {
            result: Ok(actor()),
            calls: Arc::new(Mutex::new(Vec::new())),
        };
        let backend = CrmIdentitiesBackend::new(pool(), Arc::new(session))
            .with_clock(Arc::new(|| TimestampMillis::new(500)));
        assert_eq!(read_code(&backend), "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn unpurchased_actor_fails_before_persistence() {
        let mut unpurchased = actor();
        unpurchased.crm_purchased = false;
        let session = FakeSession {
            result: Ok(unpurchased),
            calls: Arc::new(Mutex::new(Vec::new())),
        };
        assert_eq!(read_code(&backend(session)), "PACKAGE_REQUIRED");
    }

    #[test]
    fn valid_actor_without_unit_of_work_is_unavailable() {
        let session = FakeSession {
            result: Ok(actor()),
            calls: Arc::new(Mutex::new(Vec::new())),
        };
        let backend = CrmIdentitiesBackend {
            session: Arc::new(session),
            unit_of_work: None,
            clock: Arc::new(|| TimestampMillis::new(NOW)),
        };
        assert_eq!(read_code(&backend), "CRM_IDENTITIES_BACKEND_UNAVAILABLE");
    }

    #[test]
    fn persistence_mapping_keeps_business_errors_and_hides_store_errors() {
        let business = BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "Sales CRM or retained history is required.",
        );
        assert_eq!(
            persistence(PgTransactionError::Business(business)).code,
            "PACKAGE_REQUIRED"
        );
        assert_eq!(
            persistence(PgTransactionError::Persistence(PersistenceError::new(
                "FIXTURE_STORE_FAILURE"
            )))
            .code,
            "CRM_IDENTITIES_BACKEND_UNAVAILABLE"
        );
    }
}
