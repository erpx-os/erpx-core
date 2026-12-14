//! PostgreSQL adapter for the owner-local flow HTTP ingress.
//!
//! Runs each resolve/assign on one caller-owned connection through the
//! composition-bound [`FlowHttpPort`]: the per-kind purchase guard, flow
//! read and command commit (replay, serializable verdict, receipt,
//! audit, outbox) stay with their owners behind that port, exactly as
//! the retained TS route composes `requireFlowAccess` + `resolveFlow` /
//! `assignFlowPrimary`. The actor is resolved from the request headers
//! by the composition-supplied closure; this adapter mints no session,
//! actor, Company or permission. Assign runs in a transaction so a
//! refused port verdict commits nothing.
use crate::adapters::flow_http::{
    FlowHttpBackend, FlowHttpCommand, FlowHttpFuture, FlowHttpRequest, FlowHttpResponse,
};
use crate::domain::flow_http::AssignFlowInput;
use crate::domain::flow_resolution::FlowResolutionActor;
use crate::domain::routing_attention::FlowKind;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Acquire, PgConnection, PgPool};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct FlowHttpContext {
    pub actor: FlowResolutionActor,
    pub cookie: Option<String>,
}

pub trait FlowHttpPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        context: &'a FlowHttpContext,
        kind: FlowKind,
        id: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError>;
    fn assign<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        context: &'a FlowHttpContext,
        kind: FlowKind,
        id: &'a str,
        input: &'a AssignFlowInput,
        key: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError>;
}

pub type FlowHttpActorOf =
    Arc<dyn Fn(&HeaderMap) -> Result<FlowHttpContext, BusinessError> + Send + Sync>;

pub struct PgFlowHttpBackend<P> {
    pool: PgPool,
    port: P,
    actor_of: FlowHttpActorOf,
}

impl<P: FlowHttpPort> PgFlowHttpBackend<P> {
    pub fn new(pool: PgPool, port: P, actor_of: FlowHttpActorOf) -> Self {
        Self {
            pool,
            port,
            actor_of,
        }
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_WORKFLOW_UNAVAILABLE",
        "The native workflow owner is unavailable.",
    )
}

impl<P: FlowHttpPort> FlowHttpBackend for PgFlowHttpBackend<P> {
    fn execute<'a>(&'a self, request: FlowHttpRequest<'a>) -> FlowHttpFuture<'a, FlowHttpResponse> {
        Box::pin(async move {
            let context = (self.actor_of)(request.headers)?;
            let mut connection = self.pool.acquire().await.map_err(|_| unavailable())?;
            let data = match &request.command {
                FlowHttpCommand::Resolve { kind, id } => self
                    .port
                    .resolve(&mut connection, &context, *kind, id)
                    .await
                    .map_err(business)?,
                FlowHttpCommand::Assign {
                    kind,
                    id,
                    input,
                    key,
                } => {
                    let mut tx = connection.begin().await.map_err(|_| unavailable())?;
                    let data = self
                        .port
                        .assign(&mut tx, &context, *kind, id, input, key)
                        .await
                        .map_err(business)?;
                    tx.commit().await.map_err(|_| unavailable())?;
                    data
                }
            };
            Ok(FlowHttpResponse { data })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::flow_resolution::FlowResolutionActor;
    use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
    use std::sync::Mutex;

    struct Port {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl FlowHttpPort for Port {
        fn resolve<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _context: &'a FlowHttpContext,
            _kind: FlowKind,
            _id: &'a str,
        ) -> PgWorkFuture<'a, Value, BusinessError> {
            self.seen.lock().unwrap().push("resolve".into());
            Box::pin(async move { Ok(serde_json::json!({})) })
        }

        fn assign<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _context: &'a FlowHttpContext,
            _kind: FlowKind,
            _id: &'a str,
            _input: &'a AssignFlowInput,
            _key: &'a str,
        ) -> PgWorkFuture<'a, Value, BusinessError> {
            self.seen.lock().unwrap().push("assign".into());
            Box::pin(async move { Ok(serde_json::json!({})) })
        }
    }

    fn backend(
        seen: Arc<Mutex<Vec<String>>>,
        actor_error: Option<BusinessError>,
    ) -> PgFlowHttpBackend<Port> {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1:1/erpx").unwrap();
        let actor_of: FlowHttpActorOf = Arc::new(move |_headers| match &actor_error {
            Some(error) => Err(error.clone()),
            None => Ok(FlowHttpContext {
                actor: FlowResolutionActor {
                    user_id: "owner".into(),
                    company_id: "company".into(),
                    assignment_id: "assignment".into(),
                    role: "owner".into(),
                    branch_id: None,
                    department_id: None,
                    has_inventory_read: false,
                    has_commerce_read: false,
                    has_leave_evidence_read: false,
                    has_authority_context: false,
                    session_id: None,
                    authority_revision: None,
                    assignment_version: None,
                    role_revision: None,
                    identity_version: None,
                    emergency_until: None,
                    hr_appointment_version: None,
                    permissions: None,
                    display_name: None,
                },
                cookie: None,
            }),
        });
        PgFlowHttpBackend::new(pool, Port { seen }, actor_of)
    }

    fn request(headers: &HeaderMap) -> FlowHttpRequest<'_> {
        FlowHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            command: FlowHttpCommand::Resolve {
                kind: FlowKind::Order,
                id: "ord-1".into(),
            },
        }
    }

    #[tokio::test]
    async fn actor_error_propagates_before_pool_and_port() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let denied = BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in to continue.",
        );
        let backend = backend(seen.clone(), Some(denied));
        let headers = HeaderMap::new();
        let error = backend.execute(request(&headers)).await.unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn dead_pool_pins_unavailable() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend = backend(seen, None);
        let headers = HeaderMap::new();
        let error = backend.execute(request(&headers)).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "NATIVE_WORKFLOW_UNAVAILABLE");
    }
}
