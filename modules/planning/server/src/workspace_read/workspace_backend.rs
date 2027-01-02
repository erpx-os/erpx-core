use crate::workspace_read::planning_http::{
    PlanningHttpBackend, PlanningHttpFuture, PlanningHttpRequest, PlanningHttpResponse,
};
use crate::workspace_read::planning_read::PgPlanningWorkspaceRead;
use crate::workspace_read::application_planning::planning_workspace;
use crate::workspace_read::domain_planning::{PlanningActor, PlanningWorkspace, source_invalid};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, TimestampMillis,
};
use serde_json::json;
use std::sync::Arc;

pub const SESSION_CODE: &str = "PLANNING_SESSION_REQUIRED";

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        SESSION_CODE,
        "Use a current Planning account session.",
    )
}

fn company_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PLANNING_COMPANY_INVALID",
        "Use the registered Holding Company.",
    )
}

pub trait PlanningSession: Send + Sync {
    fn resolve<'a>(
        &'a self,
        request: PlanningHttpRequest<'a>,
    ) -> PlanningHttpFuture<'a, PlanningActor>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyPlanningSession;

impl PlanningSession for DenyPlanningSession {
    fn resolve<'a>(
        &'a self,
        _request: PlanningHttpRequest<'a>,
    ) -> PlanningHttpFuture<'a, PlanningActor> {
        Box::pin(async move { Err(session_required()) })
    }
}

pub trait PlanningWorkspaceTx: Send + Sync {
    fn workspace<'a>(
        &'a self,
        actor: &'a PlanningActor,
        now: TimestampMillis,
    ) -> PlanningHttpFuture<'a, PlanningWorkspace>;
}

pub struct PgPlanningWorkspaceTx {
    pool: DatabasePool,
}

impl PgPlanningWorkspaceTx {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PlanningWorkspaceTx for PgPlanningWorkspaceTx {
    fn workspace<'a>(
        &'a self,
        actor: &'a PlanningActor,
        now: TimestampMillis,
    ) -> PlanningHttpFuture<'a, PlanningWorkspace> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let actor = actor.clone();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                Box::pin(async move {
                    let mut repository = PgPlanningWorkspaceRead::new(&mut *connection);
                    let result = planning_workspace(&actor, &mut repository, now)
                        .await
                        .map_err(|error| match error {
                            PgTransactionError::Business(error) => error,
                            PgTransactionError::Persistence(_) => source_invalid(),
                        });
                    result.map_err(PgTransactionError::from)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => source_invalid(),
            })
        })
    }
}

pub struct PgPlanningHttpBackend {
    tx: Arc<dyn PlanningWorkspaceTx>,
    session: Arc<dyn PlanningSession>,
    company: CompanyId,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PgPlanningHttpBackend {
    pub fn new(
        pool: DatabasePool,
        company: CompanyId,
        session: Arc<dyn PlanningSession>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self::with_tx(Arc::new(PgPlanningWorkspaceTx::new(pool)), session, company, clock)
    }

    pub fn new_fail_closed(pool: DatabasePool, company: CompanyId, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self::new(pool, company, Arc::new(DenyPlanningSession), clock)
    }

    pub fn with_tx(
        tx: Arc<dyn PlanningWorkspaceTx>,
        session: Arc<dyn PlanningSession>,
        company: CompanyId,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self { tx, session, company, clock }
    }
}

fn validate_actor(actor: &PlanningActor, company: &CompanyId) -> Result<(), BusinessError> {
    if actor.user_id.is_empty() || actor.user_id.chars().count() > 200 {
        return Err(session_required());
    }
    if &actor.company_id != company {
        return Err(company_invalid());
    }
    Ok(())
}

impl PlanningHttpBackend for PgPlanningHttpBackend {
    fn read<'a>(
        &'a self,
        request: PlanningHttpRequest<'a>,
    ) -> PlanningHttpFuture<'a, PlanningHttpResponse> {
        Box::pin(async move {
            let actor = self.session.resolve(request).await?;
            validate_actor(&actor, &self.company)?;
            let now = self.clock.now();
            let workspace = self.tx.workspace(&actor, now).await?;
            let data = serde_json::to_value(workspace).map_err(|_| source_invalid())?;
            Ok(PlanningHttpResponse {
                data,
                context: json!({
                    "userId": actor.user_id,
                    "companyId": actor.company_id.as_str(),
                    "branchId": actor.branch_id.as_ref().map(|value| value.as_str()),
                    "departmentId": actor.department_id.as_ref().map(|value| value.as_str()),
                }),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use std::sync::Mutex;

    struct Fixed(TimestampMillis);

    impl Clock for Fixed {
        fn now(&self) -> TimestampMillis {
            self.0
        }
    }

    struct StubSession {
        actor: PlanningActor,
    }

    impl PlanningSession for StubSession {
        fn resolve<'a>(
            &'a self,
            _request: PlanningHttpRequest<'a>,
        ) -> PlanningHttpFuture<'a, PlanningActor> {
            let actor = self.actor.clone();
            Box::pin(async move { Ok(actor) })
        }
    }

    struct FakeTx {
        calls: Arc<Mutex<Vec<(PlanningActor, TimestampMillis)>>>,
    }

    impl PlanningWorkspaceTx for FakeTx {
        fn workspace<'a>(
            &'a self,
            actor: &'a PlanningActor,
            now: TimestampMillis,
        ) -> PlanningHttpFuture<'a, PlanningWorkspace> {
            self.calls.lock().unwrap().push((actor.clone(), now));
            Box::pin(async move {
                Ok(PlanningWorkspace {
                    scenarios: Vec::new(),
                    recommendations: Vec::new(),
                    resources: Vec::new(),
                    calendar: Vec::new(),
                    allocations: Vec::new(),
                })
            })
        }
    }

    fn actor(company: &str, user: &str) -> PlanningActor {
        PlanningActor {
            user_id: user.into(),
            company_id: CompanyId::new(company).unwrap(),
            branch_id: None,
            department_id: None,
            permissions: vec!["records.read".into()],
            modules: vec!["planning".into()],
            expires_at: 100,
        }
    }

    fn backend(
        session: Arc<dyn PlanningSession>,
        tx: Arc<FakeTx>,
    ) -> PgPlanningHttpBackend {
        PgPlanningHttpBackend::with_tx(
            tx,
            session,
            CompanyId::new("company-1").unwrap(),
            Arc::new(Fixed(TimestampMillis::new(99))),
        )
    }

    async fn call(backend: &PgPlanningHttpBackend) -> Result<PlanningHttpResponse, BusinessError> {
        backend
            .read(PlanningHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &HeaderMap::new(),
            })
            .await
    }

    #[tokio::test]
    async fn deny_session_fails_closed_before_any_transaction() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let tx = Arc::new(FakeTx { calls: calls.clone() });
        let backend = backend(Arc::new(DenyPlanningSession), tx);
        let error = call(&backend).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, SESSION_CODE);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn foreign_or_blank_actor_never_reaches_the_transaction() {
        for (actor, code) in [
            (actor("company-2", "planner"), "PLANNING_COMPANY_INVALID"),
            (actor("company-1", ""), SESSION_CODE),
        ] {
            let calls = Arc::new(Mutex::new(Vec::new()));
            let tx = Arc::new(FakeTx { calls: calls.clone() });
            let backend = backend(Arc::new(StubSession { actor }), tx);
            let error = call(&backend).await.unwrap_err();
            assert_eq!(error.code, code);
            assert!(calls.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn happy_path_returns_workspace_and_actor_context() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let tx = Arc::new(FakeTx { calls: calls.clone() });
        let backend = backend(
            Arc::new(StubSession { actor: actor("company-1", "planner") }),
            tx,
        );
        let response = call(&backend).await.unwrap();
        let data = response.data.as_object().unwrap();
        assert_eq!(data.len(), 5);
        for key in ["scenarios", "recommendations", "resources", "calendar", "allocations"] {
            assert!(data[key].is_array(), "{key}");
        }
        assert_eq!(response.context["userId"], "planner");
        assert_eq!(response.context["companyId"], "company-1");
        assert_eq!(response.context["branchId"], serde_json::Value::Null);
        let seen = calls.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0.company_id.as_str(), "company-1");
        assert_eq!(seen[0].1, TimestampMillis::new(99));
    }
}
