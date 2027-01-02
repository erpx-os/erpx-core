use crate::adapters::access_event_http::{
    BillingAccessEventHttpBackend, BillingAccessEventHttpFuture, BillingAccessEventHttpRequest,
    BillingAccessEventHttpResponse, BillingOwnerWriteHttpRequest, BillingOwnerWriteHttpResponse,
};
use crate::adapters::billing_owner_write::billing_owner_statement;
use crate::adapters::evidence_transfer_backend::{
    BillingEvidenceSessionPort, FailClosedBillingEvidenceSessionPort,
};
use crate::adapters::owner_write_execute::PgBillingOwnerWriteExecutor;
use crate::adapters::access_event_postgres::PgAccessEventRepository;
use crate::application::access_event::record_access_event;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId, TimestampMillis};
use serde_json::json;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

fn backend_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_ACCESS_EVENT_BACKEND_UNAVAILABLE",
        "The native Billing access event backend is unavailable.",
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

pub struct BillingAccessEventBackend {
    holding_id: HoldingId,
    session: Arc<dyn BillingEvidenceSessionPort>,
    unit_of_work: Option<PgUnitOfWork>,
    owner_executor: Option<PgBillingOwnerWriteExecutor>,
    clock: Arc<dyn Fn() -> TimestampMillis + Send + Sync>,
}

impl BillingAccessEventBackend {
    pub fn new(
        holding_id: HoldingId,
        pool: DatabasePool,
        session: Arc<dyn BillingEvidenceSessionPort>,
    ) -> Self {
        Self {
            holding_id,
            session,
            unit_of_work: Some(PgUnitOfWork::new(pool.clone())),
            owner_executor: Some(PgBillingOwnerWriteExecutor::new(pool)),
            clock: Arc::new(now_millis),
        }
    }

    pub fn fail_closed(holding_id: HoldingId) -> Self {
        Self {
            holding_id,
            session: Arc::new(FailClosedBillingEvidenceSessionPort),
            unit_of_work: None,
            owner_executor: None,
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

    fn context(&self, actor: &crate::domain::actor::BillingActor) -> Result<serde_json::Value, BusinessError> {
        serde_json::to_value(actor.context(&self.holding_id)).map_err(|_| backend_unavailable())
    }
}

impl BillingAccessEventHttpBackend for BillingAccessEventBackend {
    fn append<'a>(
        &'a self,
        request: BillingAccessEventHttpRequest<'a>,
    ) -> BillingAccessEventHttpFuture<'a, BillingAccessEventHttpResponse> {
        Box::pin(async move {
            let actor = self.session.actor(request.headers, &self.holding_id).await?;
            let now = self.now();
            actor.require_cost_command(&self.holding_id, now)?;
            let unit = self.unit_of_work.as_ref().ok_or_else(backend_unavailable)?.clone();
            let holding = self.holding_id.clone();
            let command = request.command;
            let context_actor = actor.clone();
            unit.run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let holding = holding.clone();
                let command = command.clone();
                Box::pin(async move {
                    let mut repository = PgAccessEventRepository::new(connection);
                    record_access_event(&mut repository, &actor, &holding, &command, now).await
                })
            })
            .await
            .map_err(persistence)?;
            Ok(BillingAccessEventHttpResponse {
                data: json!({"ok": true}),
                context: self.context(&context_actor)?,
            })
        })
    }

    fn owner_write<'a>(
        &'a self,
        request: BillingOwnerWriteHttpRequest<'a>,
    ) -> BillingAccessEventHttpFuture<'a, BillingOwnerWriteHttpResponse> {
        Box::pin(async move {
            let actor = self.session.actor(request.headers, &self.holding_id).await?;
            actor.require_cost_command(&self.holding_id, self.now())?;
            let statement = billing_owner_statement(&self.holding_id, request.command)?;
            Ok(BillingOwnerWriteHttpResponse {
                data: json!({"sql": statement.sql, "values": statement.values}),
                context: self.context(&actor)?,
            })
        })
    }

    fn execute_owner_write<'a>(
        &'a self,
        request: BillingOwnerWriteHttpRequest<'a>,
    ) -> BillingAccessEventHttpFuture<'a, Option<BillingOwnerWriteHttpResponse>> {
        Box::pin(async move {
            let actor = self.session.actor(request.headers, &self.holding_id).await?;
            actor.require_cost_command(&self.holding_id, self.now())?;
            let executor = self.owner_executor.as_ref().ok_or_else(backend_unavailable)?;
            let data = executor.execute(&self.holding_id, request.command).await?;
            Ok(Some(BillingOwnerWriteHttpResponse {
                data,
                context: self.context(&actor)?,
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::billing_owner_write::BillingOwnerWriteInput;
    use crate::adapters::evidence_transfer_backend::HeaderBillingEvidenceSessionPort;
    use crate::domain::access_event::{AccessEvent, AccessOutcome};
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use erpx_platform_shared_server::public::{CommandKey, RecordId};
    use std::time::Duration;

    const NOW: i64 = 1_700_000_000_000;

    fn holding(id: &str) -> HoldingId {
        HoldingId::new(id).unwrap()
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

    fn backend(id: &str) -> BillingAccessEventBackend {
        BillingAccessEventBackend::new(
            holding(id),
            pool(),
            Arc::new(HeaderBillingEvidenceSessionPort),
        )
        .with_clock(Arc::new(|| TimestampMillis::new(NOW)))
    }

    fn headers(role: Option<&str>, expires_at: Option<i64>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        headers.insert("x-erpx-context-user", "user-1".parse().unwrap());
        headers.insert("x-erpx-context-assignment", "assignment-1".parse().unwrap());
        if let Some(role) = role {
            headers.insert("x-erpx-platform-role", role.parse().unwrap());
        }
        if let Some(expires_at) = expires_at {
            headers
                .insert("x-erpx-context-expires-at", expires_at.to_string().parse().unwrap());
        }
        headers
    }

    fn event() -> AccessEvent {
        AccessEvent {
            key: CommandKey::new("billing:access:1").unwrap(),
            event_id: RecordId::new("billing-access-1").unwrap(),
            evidence_id: RecordId::new("evidence-1").unwrap(),
            outcome: AccessOutcome::Denied,
            reason: "EVIDENCE_NOT_AVAILABLE".into(),
        }
    }

    fn append_request<'a>(headers: &'a HeaderMap) -> BillingAccessEventHttpRequest<'a> {
        BillingAccessEventHttpRequest {
            host: "holding.erpxbrowser.test:3102",
            holding_slug: "acme",
            command: event(),
            headers,
        }
    }

    fn owner_input(kind: &str, values: Vec<serde_json::Value>) -> BillingOwnerWriteInput {
        BillingOwnerWriteInput {
            kind: kind.into(),
            values,
            now: NOW,
        }
    }

    fn owner_request<'a>(
        headers: &'a HeaderMap,
        input: &'a BillingOwnerWriteInput,
    ) -> BillingOwnerWriteHttpRequest<'a> {
        BillingOwnerWriteHttpRequest {
            host: "holding.erpxbrowser.test:3102",
            holding_slug: "acme",
            command: input,
            headers,
            key: "billing:owner:1",
        }
    }

    #[tokio::test]
    async fn fail_closed_backend_denies_every_path_before_work() {
        let backend = BillingAccessEventBackend::fail_closed(holding("h001"));
        let headers = headers(Some("platform_admin"), None);
        let append_err = backend.append(append_request(&headers)).await.unwrap_err();
        assert_eq!(append_err.code, "BILLING_EVIDENCE_SESSION_UNAVAILABLE");
        assert_eq!(append_err.kind, FailureKind::Unavailable);
        let input = owner_input("increment_account_version", vec![json!("h001")]);
        let write_err = backend
            .owner_write(owner_request(&headers, &input))
            .await
            .unwrap_err();
        assert_eq!(write_err.code, "BILLING_EVIDENCE_SESSION_UNAVAILABLE");
        let execute_err = backend
            .execute_owner_write(owner_request(&headers, &input))
            .await
            .unwrap_err();
        assert_eq!(execute_err.code, "BILLING_EVIDENCE_SESSION_UNAVAILABLE");
    }

    #[tokio::test]
    async fn append_requires_session_before_any_persistence() {
        let backend = backend("h001");
        let headers = headers(None, None);
        let err = backend.append(append_request(&headers)).await.unwrap_err();
        assert_eq!(err.code, "SIGN_IN_REQUIRED");
        assert_eq!(err.kind, FailureKind::Unauthenticated);
    }

    #[tokio::test]
    async fn append_and_owner_write_require_platform_admin() {
        let backend = backend("h001");
        let headers = headers(Some("platform_auditor"), None);
        let err = backend.append(append_request(&headers)).await.unwrap_err();
        assert_eq!(err.code, "FORBIDDEN");
        assert_eq!(err.kind, FailureKind::Forbidden);
        let input = owner_input("increment_account_version", vec![json!("h001")]);
        let err = backend
            .owner_write(owner_request(&headers, &input))
            .await
            .unwrap_err();
        assert_eq!(err.code, "FORBIDDEN");
        let err = backend
            .execute_owner_write(owner_request(&headers, &input))
            .await
            .unwrap_err();
        assert_eq!(err.code, "FORBIDDEN");
    }

    #[tokio::test]
    async fn expired_session_fails_before_any_persistence() {
        let backend = backend("h001");
        let headers = headers(Some("platform_admin"), Some(NOW));
        let err = backend.append(append_request(&headers)).await.unwrap_err();
        assert_eq!(err.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(err.kind, FailureKind::Conflict);
    }

    #[tokio::test]
    async fn erpx_own_holding_is_not_a_customer_target() {
        let backend = backend("h003");
        let headers = headers(Some("platform_admin"), None);
        let err = backend.append(append_request(&headers)).await.unwrap_err();
        assert_eq!(err.code, "ERPX_NOT_CUSTOMER");
        assert_eq!(err.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn owner_write_builds_allow_listed_statement_for_backend_holding() {
        let backend = backend("h002");
        let headers = headers(Some("platform_admin"), None);
        let input = owner_input("increment_account_version", vec![json!("h002")]);
        let response = backend
            .owner_write(owner_request(&headers, &input))
            .await
            .unwrap();
        assert_eq!(
            response.data,
            json!({
                "sql": "UPDATE billing_accounts SET version=version+1 WHERE holding_id=$1",
                "values": ["h002"]
            })
        );
        assert_eq!(response.context["holdingId"], json!("h002"));
        assert_eq!(response.context["role"], json!("platform_admin"));
    }

    #[tokio::test]
    async fn owner_write_rejects_placeholder_mismatch() {
        let backend = backend("h001");
        let headers = headers(Some("platform_admin"), None);
        let input = owner_input("increment_account_version", vec![]);
        let err = backend
            .owner_write(owner_request(&headers, &input))
            .await
            .unwrap_err();
        assert_eq!(err.code, "BILLING_OWNER_WRITE_INVALID");
    }
}
