use crate::adapters::quality_read::{
    PgQualityRead, lock_quality_read_sources, read_quality_detail_core,
};
use crate::adapters::quality_work_context_http::{
    QualityWorkContextBackend, QualityWorkContextFuture, QualityWorkContextRequest,
};
use crate::adapters::quality_work::FnSourceAccess;
use crate::application::quality::{
    QualityActor, QualityDetailCore, QualitySourceAccess, QualityWork,
    quality_detail_core_with_same_person, quality_work_with_same_person,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

pub type QualityWorkContextPurchaseFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

#[derive(Clone)]
pub struct QualityWorkContextSession {
    pub actor: QualityActor,
    pub snapshot: Value,
    pub same_person: Arc<dyn Fn(&str) -> bool + Send + Sync>,
}

pub trait QualityWorkContextSessionPort: Send + Sync {
    fn session<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> QualityWorkContextFuture<'a, QualityWorkContextSession>;
}

pub struct FailClosedQualityWorkContextSessionPort;

fn session_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "QUALITY_WORK_CONTEXT_SESSION_UNAVAILABLE",
        "The native Quality work-context session is unavailable.",
    )
}

impl QualityWorkContextSessionPort for FailClosedQualityWorkContextSessionPort {
    fn session<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> QualityWorkContextFuture<'a, QualityWorkContextSession> {
        Box::pin(async { Err(session_unavailable()) })
    }
}

#[derive(Clone, Debug)]
pub struct QualityHistoryWitness {
    access: QualitySourceAccess,
}

impl QualityHistoryWitness {
    pub fn new(access: QualitySourceAccess) -> Self {
        Self { access }
    }

    pub fn access(&self) -> &QualitySourceAccess {
        &self.access
    }
}

pub trait QualityWorkContextPurchasePort: Send + Sync {
    fn access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a QualityActor,
    ) -> QualityWorkContextPurchaseFuture<'a, Option<QualitySourceAccess>>;
    fn begin_history<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a QualityActor,
    ) -> QualityWorkContextPurchaseFuture<'a, QualityHistoryWitness>;
    fn finish_history<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        witness: &'a QualityHistoryWitness,
        actor: &'a QualityActor,
    ) -> QualityWorkContextPurchaseFuture<'a, ()>;
}

pub struct FailClosedQualityWorkContextPurchasePort;

fn purchase_unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "QUALITY_WORK_CONTEXT_PURCHASE_UNAVAILABLE",
        "The native Quality work-context purchase surface is unavailable.",
    )
    .into()
}

impl QualityWorkContextPurchasePort for FailClosedQualityWorkContextPurchasePort {
    fn access<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a QualityActor,
    ) -> QualityWorkContextPurchaseFuture<'a, Option<QualitySourceAccess>> {
        Box::pin(async { Err(purchase_unavailable()) })
    }

    fn begin_history<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a QualityActor,
    ) -> QualityWorkContextPurchaseFuture<'a, QualityHistoryWitness> {
        Box::pin(async { Err(purchase_unavailable()) })
    }

    fn finish_history<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _witness: &'a QualityHistoryWitness,
        _actor: &'a QualityActor,
    ) -> QualityWorkContextPurchaseFuture<'a, ()> {
        Box::pin(async { Err(purchase_unavailable()) })
    }
}

fn backend_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "QUALITY_WORK_CONTEXT_BACKEND_UNAVAILABLE",
        "The native Quality work-context backend is unavailable.",
    )
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "QUALITY_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn hold_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "QUALITY_HOLD_NOT_FOUND",
        "Quality hold not found.",
    )
}

fn persistence(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => backend_unavailable(),
    }
}

fn require_read(actor: &QualityActor) -> Result<(), BusinessError> {
    if actor.can("quality.read") {
        Ok(())
    } else {
        Err(scope())
    }
}

pub struct PgQualityWorkContextBackend {
    session: Arc<dyn QualityWorkContextSessionPort>,
    purchase: Arc<dyn QualityWorkContextPurchasePort>,
    unit_of_work: Option<PgUnitOfWork>,
}

impl PgQualityWorkContextBackend {
    pub fn new(
        pool: DatabasePool,
        session: Arc<dyn QualityWorkContextSessionPort>,
        purchase: Arc<dyn QualityWorkContextPurchasePort>,
    ) -> Self {
        Self {
            session,
            purchase,
            unit_of_work: Some(PgUnitOfWork::new(pool)),
        }
    }

    pub fn fail_closed() -> Self {
        Self {
            session: Arc::new(FailClosedQualityWorkContextSessionPort),
            purchase: Arc::new(FailClosedQualityWorkContextPurchasePort),
            unit_of_work: None,
        }
    }

    async fn resolve(
        &self,
        request: &QualityWorkContextRequest<'_>,
    ) -> Result<QualityWorkContextSession, BusinessError> {
        let session = self
            .session
            .session(request.headers, request.host, request.holding_slug)
            .await?;
        require_read(&session.actor)?;
        Ok(session)
    }

    fn unit(&self) -> Result<&PgUnitOfWork, BusinessError> {
        self.unit_of_work.as_ref().ok_or_else(backend_unavailable)
    }
}

impl QualityWorkContextBackend for PgQualityWorkContextBackend {
    fn work<'a>(
        &'a self,
        request: QualityWorkContextRequest<'a>,
    ) -> QualityWorkContextFuture<'a, (QualityWork, Value)> {
        Box::pin(async move {
            let session = self.resolve(&request).await?;
            let unit = self.unit()?.clone();
            let purchase = self.purchase.clone();
            let actor = session.actor;
            let snapshot = session.snapshot;
            let same_person = session.same_person;
            unit.run_once(TransactionOptions::default(), move |connection| {
                let purchase = purchase.clone();
                let actor = actor.clone();
                let snapshot = snapshot.clone();
                let same_person = same_person.clone();
                Box::pin(async move {
                    lock_quality_read_sources(connection).await?;
                    let access = purchase.access(connection, &actor).await?;
                    let mut repository = PgQualityRead { connection };
                    let sp: &(dyn Fn(&str) -> bool + Send + Sync) = same_person.as_ref();
                    let work = match access {
                        Some(access) => {
                            let gate = FnSourceAccess::new(move |_| Some(access.clone()));
                            quality_work_with_same_person(
                                &actor,
                                &mut repository,
                                &gate,
                                |user: &str| sp(user),
                            )
                            .await?
                        }
                        None => {
                            let gate = FnSourceAccess::new(|_| None::<QualitySourceAccess>);
                            quality_work_with_same_person(
                                &actor,
                                &mut repository,
                                &gate,
                                |user: &str| sp(user),
                            )
                            .await?
                        }
                    };
                    Ok((work, snapshot))
                })
            })
            .await
            .map_err(persistence)
        })
    }

    fn detail_core<'a>(
        &'a self,
        request: QualityWorkContextRequest<'a>,
    ) -> QualityWorkContextFuture<'a, (QualityDetailCore, Value)> {
        Box::pin(async move {
            let id = request.id.ok_or_else(hold_not_found)?.to_owned();
            let session = self.resolve(&request).await?;
            let unit = self.unit()?.clone();
            let purchase = self.purchase.clone();
            let actor = session.actor;
            let snapshot = session.snapshot;
            let same_person = session.same_person;
            unit.run_once(TransactionOptions::default(), move |connection| {
                let purchase = purchase.clone();
                let actor = actor.clone();
                let snapshot = snapshot.clone();
                let same_person = same_person.clone();
                let id = id.clone();
                Box::pin(async move {
                    lock_quality_read_sources(connection).await?;
                    let witness = purchase.begin_history(connection, &actor).await?;
                    let Some(source) = read_quality_detail_core(
                        connection,
                        &actor.company_id,
                        actor.branch_id.as_ref(),
                        &id,
                    )
                    .await?
                    else {
                        return Err(hold_not_found().into());
                    };
                    purchase
                        .finish_history(connection, &witness, &actor)
                        .await?;
                    let same_person: &dyn Fn(&str) -> bool = same_person.as_ref();
                    let core = quality_detail_core_with_same_person(
                        &actor,
                        source.data().clone(),
                        same_person,
                    )?;
                    Ok((core, snapshot))
                })
            })
            .await
            .map_err(persistence)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PersistenceError, PoolLimits, connect_pool_lazy,
    };
    use erpx_platform_shared_server::public::{CompanyId, RecordId, UserId};
    use serde_json::json;
    use std::sync::Mutex;
    use std::time::Duration;

    fn actor(permissions: &[&str]) -> QualityActor {
        QualityActor {
            user_id: UserId::new("inspector").unwrap(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: Some(RecordId::new("branch").unwrap()),
            department_id: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
        }
    }

    fn pool() -> DatabasePool {
        let config = DatabaseConfig::from_url("postgres://unused.invalid/erpx").unwrap();
        connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(1),
            },
        )
        .unwrap()
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    #[derive(Clone)]
    struct FakeSession {
        result: Result<QualityWorkContextSession, BusinessError>,
        calls: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl FakeSession {
        fn ok(actor: QualityActor) -> Self {
            Self {
                result: Ok(QualityWorkContextSession {
                    actor,
                    snapshot: json!({"companyId": "company"}),
                    same_person: Arc::new(|_| false),
                }),
                calls: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl QualityWorkContextSessionPort for FakeSession {
        fn session<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            host: &'a str,
            holding_slug: &'a str,
        ) -> QualityWorkContextFuture<'a, QualityWorkContextSession> {
            self.calls
                .lock()
                .expect("calls")
                .push((host.to_owned(), holding_slug.to_owned()));
            let result = self.result.clone();
            Box::pin(async move { result })
        }
    }

    struct FakePurchase {
        calls: Arc<Mutex<Vec<&'static str>>>,
    }

    impl FakePurchase {
        fn new() -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl QualityWorkContextPurchasePort for FakePurchase {
        fn access<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a QualityActor,
        ) -> QualityWorkContextPurchaseFuture<'a, Option<QualitySourceAccess>> {
            self.calls.lock().expect("calls").push("access");
            Box::pin(async { Ok(None) })
        }

        fn begin_history<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a QualityActor,
        ) -> QualityWorkContextPurchaseFuture<'a, QualityHistoryWitness> {
            self.calls.lock().expect("calls").push("begin_history");
            Box::pin(async {
                Ok(QualityHistoryWitness::new(QualitySourceAccess {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                    revision: "rev-1".to_owned(),
                }))
            })
        }

        fn finish_history<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _witness: &'a QualityHistoryWitness,
            _actor: &'a QualityActor,
        ) -> QualityWorkContextPurchaseFuture<'a, ()> {
            self.calls.lock().expect("calls").push("finish_history");
            Box::pin(async { Ok(()) })
        }
    }

    fn request<'a>(headers: &'a HeaderMap, id: Option<&'a str>) -> QualityWorkContextRequest<'a> {
        QualityWorkContextRequest {
            host: "acme.jesadakorn.com",
            holding_slug: "acme",
            headers,
            id,
        }
    }

    fn backend(session: FakeSession) -> (PgQualityWorkContextBackend, Arc<Mutex<Vec<&'static str>>>) {
        let purchase = FakePurchase::new();
        let calls = purchase.calls.clone();
        (
            PgQualityWorkContextBackend::new(pool(), Arc::new(session), Arc::new(purchase)),
            calls,
        )
    }

    #[test]
    fn fail_closed_denies_session_before_work() {
        let backend = PgQualityWorkContextBackend::fail_closed();
        let headers = HeaderMap::new();
        let error = block_on(backend.work(request(&headers, None))).unwrap_err();
        assert_eq!(error.code, "QUALITY_WORK_CONTEXT_SESSION_UNAVAILABLE");
        let error = block_on(backend.detail_core(request(&headers, Some("hold-1")))).unwrap_err();
        assert_eq!(error.code, "QUALITY_WORK_CONTEXT_SESSION_UNAVAILABLE");
    }

    #[tokio::test]
    async fn session_error_propagates_with_exact_target() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let session = FakeSession {
            result: Err(BusinessError::new(
                FailureKind::Unauthenticated,
                "QUALITY_WORK_CONTEXT_SESSION_TEST",
                "Fixture session refusal.",
            )),
            calls: calls.clone(),
        };
        let (backend, _) = backend(session);
        let headers = HeaderMap::new();
        let error = backend.work(request(&headers, None)).await.unwrap_err();
        assert_eq!(error.code, "QUALITY_WORK_CONTEXT_SESSION_TEST");
        assert_eq!(
            calls.lock().expect("calls").as_slice(),
            [("acme.jesadakorn.com".to_owned(), "acme".to_owned())]
        );
    }

    #[tokio::test]
    async fn missing_read_permission_fails_before_purchase_or_persistence() {
        let (backend, purchase_calls) = backend(FakeSession::ok(actor(&[])));
        let headers = HeaderMap::new();
        let error = backend.work(request(&headers, None)).await.unwrap_err();
        assert_eq!(error.code, "QUALITY_SCOPE_REQUIRED");
        let error = backend.detail_core(request(&headers, Some("hold-1"))).await.unwrap_err();
        assert_eq!(error.code, "QUALITY_SCOPE_REQUIRED");
        assert!(purchase_calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn valid_actor_without_unit_of_work_is_unavailable() {
        let backend = PgQualityWorkContextBackend {
            session: Arc::new(FakeSession::ok(actor(&["quality.read"]))),
            purchase: Arc::new(FakePurchase::new()),
            unit_of_work: None,
        };
        let headers = HeaderMap::new();
        let error = block_on(backend.work(request(&headers, None))).unwrap_err();
        assert_eq!(error.code, "QUALITY_WORK_CONTEXT_BACKEND_UNAVAILABLE");
    }

    #[tokio::test]
    async fn detail_core_without_id_is_not_found_before_session() {
        let session = FakeSession::ok(actor(&["quality.read"]));
        let calls = session.calls.clone();
        let (backend, _) = backend(session);
        let headers = HeaderMap::new();
        let error = backend.detail_core(request(&headers, None)).await.unwrap_err();
        assert_eq!(error.code, "QUALITY_HOLD_NOT_FOUND");
        assert!(calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn persistence_mapping_keeps_business_and_hides_store_errors() {
        let business = BusinessError::new(
            FailureKind::Forbidden,
            "QUALITY_SCOPE_REQUIRED",
            "Choose the current authorized Company workspace.",
        );
        assert_eq!(
            persistence(Error::Business(business)).code,
            "QUALITY_SCOPE_REQUIRED"
        );
        assert_eq!(
            persistence(Error::Persistence(PersistenceError::new(
                "FIXTURE_STORE_FAILURE"
            )))
            .code,
            "QUALITY_WORK_CONTEXT_BACKEND_UNAVAILABLE"
        );
    }

    #[test]
    fn fail_closed_purchase_port_is_unavailable() {
        match purchase_unavailable() {
            Error::Business(error) => {
                assert_eq!(error.code, "QUALITY_WORK_CONTEXT_PURCHASE_UNAVAILABLE");
                assert_eq!(error.kind, FailureKind::Unavailable);
            }
            Error::Persistence(_) => panic!("purchase refusal must stay a business error"),
        }
    }
}
