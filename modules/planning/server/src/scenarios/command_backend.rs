use crate::scenarios::manufacturing_release::PlanningReleaseFactory;
use crate::scenarios::planning_command_http::{
    PlanningCommandHttpBackend, PlanningCommandHttpCommand, PlanningCommandHttpFuture,
    PlanningCommandHttpRequest, PlanningCommandHttpResponse,
};
use crate::resources::resources::PgPlanningResources;
use crate::scenarios::scenario::PgPlanningScenarios;
use crate::resources::application_resources::{save_calendar, save_resource};
use crate::scenarios::application_scenario::{calculate_scenario, cancel_scenario, review_recommendation};
use crate::workspace_read::domain_planning::PlanningActor;
use crate::resources::domain_resources::{CalendarRequest, ResourceRequest};
use crate::scenarios::domain_scenario::{CalculateRequest, CancelRequest, ReviewRequest, request_invalid};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, TimestampMillis,
};
use serde_json::{Value, json};
use std::sync::Arc;

pub const SESSION_CODE: &str = "PLANNING_COMMAND_SESSION_REQUIRED";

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

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLANNING_COMMAND_UNAVAILABLE",
        "The native Planning command service is unavailable.",
    )
}

#[derive(Clone, Debug)]
pub enum PlanningCommandInput {
    Calculate {
        key: CommandKey,
        request: CalculateRequest,
    },
    Cancel {
        key: CommandKey,
        scenario_id: String,
        request: CancelRequest,
    },
    Review {
        key: CommandKey,
        recommendation_id: String,
        request: ReviewRequest,
    },
    CreateResource {
        key: CommandKey,
        request: ResourceRequest,
    },
    UpdateResource {
        key: CommandKey,
        resource_id: String,
        request: ResourceRequest,
    },
    SaveCalendar {
        key: CommandKey,
        resource_id: String,
        request: CalendarRequest,
    },
}

fn parse(command: PlanningCommandHttpCommand) -> Result<PlanningCommandInput, BusinessError> {
    match command {
        PlanningCommandHttpCommand::Calculate {
            body,
            idempotency_key,
        } => Ok(PlanningCommandInput::Calculate {
            key: CommandKey::new(idempotency_key)?,
            request: serde_json::from_value(body).map_err(|_| request_invalid())?,
        }),
        PlanningCommandHttpCommand::Cancel {
            scenario_id,
            body,
            idempotency_key,
        } => Ok(PlanningCommandInput::Cancel {
            key: CommandKey::new(idempotency_key)?,
            scenario_id,
            request: serde_json::from_value(body).map_err(|_| request_invalid())?,
        }),
        PlanningCommandHttpCommand::Review {
            recommendation_id,
            body,
            idempotency_key,
        } => Ok(PlanningCommandInput::Review {
            key: CommandKey::new(idempotency_key)?,
            recommendation_id,
            request: serde_json::from_value(body).map_err(|_| request_invalid())?,
        }),
        PlanningCommandHttpCommand::CreateResource {
            body,
            idempotency_key,
        } => Ok(PlanningCommandInput::CreateResource {
            key: CommandKey::new(idempotency_key)?,
            request: serde_json::from_value(body).map_err(|_| request_invalid())?,
        }),
        PlanningCommandHttpCommand::UpdateResource {
            resource_id,
            body,
            idempotency_key,
        } => Ok(PlanningCommandInput::UpdateResource {
            key: CommandKey::new(idempotency_key)?,
            resource_id,
            request: serde_json::from_value(body).map_err(|_| request_invalid())?,
        }),
        PlanningCommandHttpCommand::SaveCalendar {
            resource_id,
            body,
            idempotency_key,
        } => Ok(PlanningCommandInput::SaveCalendar {
            key: CommandKey::new(idempotency_key)?,
            resource_id,
            request: serde_json::from_value(body).map_err(|_| request_invalid())?,
        }),
    }
}

pub struct PlanningCommandSessionRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub trait PlanningCommandSession: Send + Sync {
    fn resolve<'a>(
        &'a self,
        request: PlanningCommandSessionRequest<'a>,
    ) -> PlanningCommandHttpFuture<'a, PlanningActor>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyPlanningCommandSession;

impl PlanningCommandSession for DenyPlanningCommandSession {
    fn resolve<'a>(
        &'a self,
        _request: PlanningCommandSessionRequest<'a>,
    ) -> PlanningCommandHttpFuture<'a, PlanningActor> {
        Box::pin(async move { Err(session_required()) })
    }
}

pub trait PlanningCommandTx: Send + Sync {
    fn execute<'a>(
        &'a self,
        actor: &'a PlanningActor,
        input: PlanningCommandInput,
        now: TimestampMillis,
    ) -> PlanningCommandHttpFuture<'a, Value>;
}

pub struct PgPlanningCommandTx {
    pool: DatabasePool,
    release: Option<Arc<dyn PlanningReleaseFactory>>,
}

impl PgPlanningCommandTx {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool, release: None }
    }

    pub fn with_release(pool: DatabasePool, release: Arc<dyn PlanningReleaseFactory>) -> Self {
        Self {
            pool,
            release: Some(release),
        }
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

impl PlanningCommandTx for PgPlanningCommandTx {
    fn execute<'a>(
        &'a self,
        actor: &'a PlanningActor,
        input: PlanningCommandInput,
        now: TimestampMillis,
    ) -> PlanningCommandHttpFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let release = self.release.clone();
        let actor = actor.clone();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let release = release.clone();
                let input = input.clone();
                Box::pin(async move {
                    let result: Result<Value, BusinessError> = match input {
                        PlanningCommandInput::Calculate { key, request } => {
                            let mut ports = PgPlanningScenarios::new(&mut *connection);
                            calculate_scenario(&mut ports, &actor, &key, request, now)
                                .await
                                .map_err(business)
                        }
                        PlanningCommandInput::Cancel {
                            key,
                            scenario_id,
                            request,
                        } => {
                            let mut ports = PgPlanningScenarios::new(&mut *connection);
                            cancel_scenario(&mut ports, &actor, &key, &scenario_id, request, now)
                                .await
                                .map_err(business)
                        }
                        PlanningCommandInput::Review {
                            key,
                            recommendation_id,
                            request,
                        } => {
                            let mut ports = match &release {
                                Some(factory) => {
                                    PgPlanningScenarios::with_release(&mut *connection, factory.as_ref())
                                }
                                None => PgPlanningScenarios::new(&mut *connection),
                            };
                            review_recommendation(
                                &mut ports,
                                &actor,
                                &key,
                                &recommendation_id,
                                request,
                                now,
                            )
                            .await
                            .map_err(business)
                        }
                        PlanningCommandInput::CreateResource { key, request } => {
                            let mut ports = PgPlanningResources::new(&mut *connection);
                            save_resource(&mut ports, &actor, &key, None, request, now)
                                .await
                                .map_err(business)
                        }
                        PlanningCommandInput::UpdateResource {
                            key,
                            resource_id,
                            request,
                        } => {
                            let mut ports = PgPlanningResources::new(&mut *connection);
                            save_resource(
                                &mut ports,
                                &actor,
                                &key,
                                Some(&resource_id),
                                request,
                                now,
                            )
                            .await
                            .map_err(business)
                        }
                        PlanningCommandInput::SaveCalendar {
                            key,
                            resource_id,
                            request,
                        } => {
                            let mut ports = PgPlanningResources::new(&mut *connection);
                            save_calendar(&mut ports, &actor, &key, &resource_id, request, now)
                                .await
                                .map_err(business)
                        }
                    };
                    result.map_err(PgTransactionError::from)
                })
            })
            .await
            .map_err(business)
        })
    }
}

pub struct PgPlanningCommandHttpBackend {
    tx: Arc<dyn PlanningCommandTx>,
    session: Arc<dyn PlanningCommandSession>,
    company: CompanyId,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PgPlanningCommandHttpBackend {
    pub fn new(
        pool: DatabasePool,
        company: CompanyId,
        session: Arc<dyn PlanningCommandSession>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self::with_tx(Arc::new(PgPlanningCommandTx::new(pool)), session, company, clock)
    }

    pub fn with_release(
        pool: DatabasePool,
        release: Arc<dyn PlanningReleaseFactory>,
        company: CompanyId,
        session: Arc<dyn PlanningCommandSession>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self::with_tx(
            Arc::new(PgPlanningCommandTx::with_release(pool, release)),
            session,
            company,
            clock,
        )
    }

    pub fn new_fail_closed(
        pool: DatabasePool,
        company: CompanyId,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self::new(pool, company, Arc::new(DenyPlanningCommandSession), clock)
    }

    pub fn with_tx(
        tx: Arc<dyn PlanningCommandTx>,
        session: Arc<dyn PlanningCommandSession>,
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

impl PlanningCommandHttpBackend for PgPlanningCommandHttpBackend {
    fn execute<'a>(
        &'a self,
        request: PlanningCommandHttpRequest<'a>,
    ) -> PlanningCommandHttpFuture<'a, PlanningCommandHttpResponse> {
        Box::pin(async move {
            let actor = self
                .session
                .resolve(PlanningCommandSessionRequest {
                    host: request.host,
                    holding_slug: request.holding_slug,
                    headers: request.headers,
                })
                .await?;
            validate_actor(&actor, &self.company)?;
            let input = parse(request.command)?;
            let now = self.clock.now();
            let data = self.tx.execute(&actor, input, now).await?;
            Ok(PlanningCommandHttpResponse {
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

    impl PlanningCommandSession for StubSession {
        fn resolve<'a>(
            &'a self,
            _request: PlanningCommandSessionRequest<'a>,
        ) -> PlanningCommandHttpFuture<'a, PlanningActor> {
            let actor = self.actor.clone();
            Box::pin(async move { Ok(actor) })
        }
    }

    struct FakeTx {
        calls: Arc<Mutex<Vec<(String, String, TimestampMillis)>>>,
    }

    impl PlanningCommandTx for FakeTx {
        fn execute<'a>(
            &'a self,
            actor: &'a PlanningActor,
            input: PlanningCommandInput,
            now: TimestampMillis,
        ) -> PlanningCommandHttpFuture<'a, Value> {
            let (kind, key) = match &input {
                PlanningCommandInput::Calculate { key, .. } => ("calculate", key.as_str()),
                PlanningCommandInput::Cancel { key, .. } => ("cancel", key.as_str()),
                PlanningCommandInput::Review { key, .. } => ("review", key.as_str()),
                PlanningCommandInput::CreateResource { key, .. } => ("create-resource", key.as_str()),
                PlanningCommandInput::UpdateResource { key, .. } => ("update-resource", key.as_str()),
                PlanningCommandInput::SaveCalendar { key, .. } => ("save-calendar", key.as_str()),
            };
            self.calls
                .lock()
                .unwrap()
                .push((kind.into(), key.into(), now));
            let company = actor.company_id.as_str().to_owned();
            let kind = kind.to_owned();
            let key = key.to_owned();
            Box::pin(async move { Ok(json!({"kind": kind, "key": key, "companyId": company})) })
        }
    }

    fn actor(company: &str, user: &str) -> PlanningActor {
        PlanningActor {
            user_id: user.into(),
            company_id: CompanyId::new(company).unwrap(),
            branch_id: None,
            department_id: None,
            permissions: vec!["records.write".into(), "records.review".into()],
            modules: vec!["planning".into()],
            expires_at: 100,
        }
    }

    fn backend(session: Arc<dyn PlanningCommandSession>, tx: Arc<FakeTx>) -> PgPlanningCommandHttpBackend {
        PgPlanningCommandHttpBackend::with_tx(
            tx,
            session,
            CompanyId::new("company-1").unwrap(),
            Arc::new(Fixed(TimestampMillis::new(99))),
        )
    }

    fn request<'a>(
        headers: &'a HeaderMap,
        command: PlanningCommandHttpCommand,
    ) -> PlanningCommandHttpRequest<'a> {
        PlanningCommandHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            command,
        }
    }

    fn calculate() -> PlanningCommandHttpCommand {
        PlanningCommandHttpCommand::Calculate {
            body: json!({
                "warehouseId": "warehouse-1",
                "specificationId": "specification-1",
                "specificationVersion": 2,
                "dueDate": "2026-11-04",
            }),
            idempotency_key: "calc-key-1".into(),
        }
    }

    #[tokio::test]
    async fn deny_session_fails_closed_before_any_transaction() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let tx = Arc::new(FakeTx { calls: calls.clone() });
        let backend = backend(Arc::new(DenyPlanningCommandSession), tx);
        let headers = HeaderMap::new();
        let error = backend.execute(request(&headers, calculate())).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, SESSION_CODE);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn foreign_company_never_reaches_the_transaction() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let tx = Arc::new(FakeTx { calls: calls.clone() });
        let backend = backend(Arc::new(StubSession { actor: actor("company-2", "planner") }), tx);
        let headers = HeaderMap::new();
        let error = backend.execute(request(&headers, calculate())).await.unwrap_err();
        assert_eq!(error.code, "PLANNING_COMPANY_INVALID");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn malformed_body_never_reaches_the_transaction() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let tx = Arc::new(FakeTx { calls: calls.clone() });
        let backend = backend(Arc::new(StubSession { actor: actor("company-1", "planner") }), tx);
        let headers = HeaderMap::new();
        let error = backend
            .execute(request(&headers, PlanningCommandHttpCommand::Calculate {
                body: json!({"warehouseId": "warehouse-1"}),
                idempotency_key: "calc-key-1".into(),
            }))
            .await
            .unwrap_err();
        assert_eq!(error.code, request_invalid().code);
        assert!(calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn happy_path_dispatches_calculate_and_returns_actor_context() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let tx = Arc::new(FakeTx { calls: calls.clone() });
        let backend = backend(Arc::new(StubSession { actor: actor("company-1", "planner") }), tx);
        let headers = HeaderMap::new();
        let response = backend.execute(request(&headers, calculate())).await.unwrap();
        assert_eq!(response.data["kind"], "calculate");
        assert_eq!(response.data["key"], "calc-key-1");
        assert_eq!(response.context["userId"], "planner");
        assert_eq!(response.context["companyId"], "company-1");
        let seen = calls.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, "calculate");
        assert_eq!(seen[0].1, "calc-key-1");
        assert_eq!(seen[0].2, TimestampMillis::new(99));
    }

    #[tokio::test]
    async fn cancel_dispatch_keeps_scenario_scope() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let tx = Arc::new(FakeTx { calls: calls.clone() });
        let backend = backend(Arc::new(StubSession { actor: actor("company-1", "planner") }), tx);
        let headers = HeaderMap::new();
        let response = backend
            .execute(request(&headers, PlanningCommandHttpCommand::Cancel {
                scenario_id: "scenario-1".into(),
                body: json!({"action": "cancel", "expectedVersion": 3, "reason": "No longer needed"}),
                idempotency_key: "cancel-key-1".into(),
            }))
            .await
            .unwrap();
        assert_eq!(response.data["kind"], "cancel");
        assert_eq!(response.data["companyId"], "company-1");
    }
}
