#![cfg(feature = "private-field-api")]
use erpx_commerce_server::public::commerce_notifications_http::{
    CommerceNotificationsHttpBackend, CommerceNotificationsHttpFuture,
    CommerceNotificationsHttpRequest,
};
use erpx_commerce_server::public::commerce_overview_backend::{
    CommerceOverviewActor, CommerceOverviewBackend, CommerceOverviewBackendFuture,
    CommerceOverviewSessionPort,
};
use erpx_commerce_server::public::commerce_overview_http::CommerceOverviewHttpRequest;
use erpx_commerce_server::public::commerce_pricing_backend::{
    CommercePricingActor, CommercePricingBackend, CommercePricingBackendFuture,
    CommercePricingMode, CommercePricingPurchase, CommercePricingSessionPort,
};
use erpx_commerce_server::public::commerce_pricing_commands_http::{
    CommercePricingCommandsHttpBackend, CommercePricingCommandsHttpFuture,
    CommercePricingCommandsHttpRequest,
};
use erpx_commerce_server::public::commerce_pricing_http::CommercePricingHttpRequest;
use erpx_finance_server::public::document_history::FinanceEnforcementMode;
use erpx_commerce_server::public::native_commerce_read_exec::{
    CommerceReadActor, CommerceReadSessionPort, DenyCommerceReadSession,
};
use erpx_finance_server::public::native_r3_posting_prereq::{
    PostingPrereqPurchasePort, PostingPrereqSessionPort,
};
use erpx_identity_access_server::public::AccountPolicy;
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, FailureKind, HoldingId,
};
use erpx_sales_server::public::notification_commands::{
    NotificationHttpBackend, NotificationHttpCommand, NotificationHttpRequest, parse_queue,
    parse_retry, parse_settings,
};
use erpx_sales_server::public::sales_notification_reconciliation::{
    ReconcileHttpBackend, ReconcileHttpRequest, parse_input,
};
use erpx_sales_server::public::sales_price_lists_http::{
    PriceListHttpBackend, PriceListHttpCommand, PriceListHttpRequest, parse_create, parse_decision,
    parse_update,
};
use serde_json::Value;
use std::sync::Arc;

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "COMMERCE_READ_SESSION_REQUIRED",
        "Use a current Commerce work session.",
    )
}

fn required_header(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let value = values
        .next()
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .map(str::to_owned);
    if values.next().is_some() {
        return Err(session_required());
    }
    value.ok_or_else(session_required)
}

pub struct DevelopmentCommerceReadSessionPort;

impl CommerceReadSessionPort for DevelopmentCommerceReadSessionPort {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> erpx_commerce_server::public::native_commerce_read_exec::CommerceReadActorFuture<'a> {
        Box::pin(async move {
            let company = required_header(headers, CONTEXT_COMPANY)?;
            if host.is_empty() && !holding_slug.is_empty() && holding_slug != company {
                return Err(session_required());
            }
            let user = required_header(headers, CONTEXT_USER)?;
            Ok(CommerceReadActor::new(&user, &company, true))
        })
    }
}

pub fn commerce_read_session(test_or_development: bool) -> Arc<dyn CommerceReadSessionPort> {
    if test_or_development {
        Arc::new(DevelopmentCommerceReadSessionPort)
    } else {
        Arc::new(DenyCommerceReadSession)
    }
}

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn business(
    error: PgTransactionError<BusinessError>,
    code: &'static str,
    message: &'static str,
) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(code, message),
    }
}

struct Reads {
    sessions: Arc<dyn PostingPrereqSessionPort>,
    purchases: Arc<dyn PostingPrereqPurchasePort>,
    pool: DatabasePool,
}

impl Reads {
    fn mode(&self) -> Result<FinanceEnforcementMode, BusinessError> {
        crate::commerce_invoicing::finance_enforcement_mode()
    }

    async fn order_kinds(&self, company_id: &str) -> Result<Option<String>, BusinessError> {
        let mode = self.mode()?;
        if mode == FinanceEnforcementMode::Disabled {
            return Ok(None);
        }
        let mut connection = self.pool.raw().acquire().await.map_err(|_| {
            unavailable(
                "COMMERCE_OVERVIEW_UNAVAILABLE",
                "The Commerce overview service is unavailable.",
            )
        })?;
        let capabilities: [&'static str; 3] = ["sales.quotes", "sales.orders", "supply.purchasing"];
        let accesses = self
            .purchases
            .read_purchased_accesses(&mut connection, mode, company_id, &capabilities)
            .await
            .map_err(|error| {
                business(
                    error,
                    "COMMERCE_OVERVIEW_UNAVAILABLE",
                    "The Commerce overview service is unavailable.",
                )
            })?;
        let kinds: Vec<&str> = [
            ("quote", "sales.quotes"),
            ("sales", "sales.orders"),
            ("purchase", "supply.purchasing"),
        ]
        .into_iter()
        .filter(|(_, capability)| {
            accesses
                .get(*capability)
                .is_some_and(|access| access.history)
        })
        .map(|(kind, _)| kind)
        .collect();
        Ok(Some(kinds.join(",")))
    }

    async fn pricing_purchase(
        &self,
        company_id: &str,
    ) -> Result<Option<CommercePricingPurchase>, BusinessError> {
        let mode = self.mode()?;
        if mode == FinanceEnforcementMode::Disabled {
            return Ok(None);
        }
        let mut connection = self.pool.raw().acquire().await.map_err(|_| {
            unavailable(
                "COMMERCE_PRICING_UNAVAILABLE",
                "The Commerce pricing workspace service is unavailable.",
            )
        })?;
        let accesses = self
            .purchases
            .read_purchased_accesses(&mut connection, mode, company_id, &["sales.orders"])
            .await
            .map_err(|error| {
                business(
                    error,
                    "COMMERCE_PRICING_UNAVAILABLE",
                    "The Commerce pricing workspace service is unavailable.",
                )
            })?;
        let access = accesses.get("sales.orders").ok_or_else(|| {
            unavailable(
                "COMMERCE_PRICING_UNAVAILABLE",
                "The Commerce pricing workspace service is unavailable.",
            )
        })?;
        Ok(Some(CommercePricingPurchase {
            new_work: access.new_work,
            settle_existing: access.settle_existing,
            history: access.history,
            revision: access.revision.clone(),
        }))
    }
}

struct OverviewSession {
    reads: Reads,
}

impl CommerceOverviewSessionPort for OverviewSession {
    fn resolve<'a>(
        &'a self,
        request: CommerceOverviewHttpRequest<'a>,
    ) -> CommerceOverviewBackendFuture<'a, CommerceOverviewActor> {
        Box::pin(async move {
            let session = self
                .reads
                .sessions
                .resolve(request.host, request.holding_slug, request.headers)
                .await?;
            let order_kinds = self.reads.order_kinds(&session.actor.company_id).await?;
            Ok(CommerceOverviewActor {
                company_id: session.actor.company_id.clone(),
                branch_id: session.actor.branch_id.clone(),
                department_id: session.actor.department_id.clone(),
                commerce_read: session.has_permission("commerce.read"),
                order_kinds,
            })
        })
    }
}

struct PricingSession {
    reads: Reads,
}

impl CommercePricingSessionPort for PricingSession {
    fn resolve<'a>(
        &'a self,
        request: CommercePricingHttpRequest<'a>,
    ) -> CommercePricingBackendFuture<'a, CommercePricingActor> {
        Box::pin(async move {
            let session = self
                .reads
                .sessions
                .resolve(request.host, request.holding_slug, request.headers)
                .await?;
            let mode = match self.reads.mode()? {
                FinanceEnforcementMode::Disabled => CommercePricingMode::Disabled,
                FinanceEnforcementMode::Shadow => CommercePricingMode::Shadow,
                FinanceEnforcementMode::Enforced => CommercePricingMode::Enforced,
            };
            let purchase = self
                .reads
                .pricing_purchase(&session.actor.company_id)
                .await?;
            Ok(CommercePricingActor {
                company_id: session.actor.company_id.clone(),
                branch_id: session.actor.branch_id.clone(),
                department_id: session.actor.department_id.clone(),
                commerce_read: session.has_permission("commerce.read"),
                commerce_sales: session.has_permission("commerce.sales"),
                can_approve: session.has_permission("commerce.approve"),
                current: true,
                mode,
                purchase,
            })
        })
    }
}

fn reads(
    pool: DatabasePool,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
) -> Reads {
    Reads {
        sessions: Arc::new(
            crate::posting_prereq_bind::PostingPrereqSessionAdapter::new(authorizer, policy),
        ),
        purchases: Arc::new(crate::posting_prereq_bind::PostingPrereqPurchaseAdapter::new(holding)),
        pool,
    }
}

pub(crate) fn commerce_overview_backend(
    pool: DatabasePool,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
) -> Arc<CommerceOverviewBackend> {
    Arc::new(CommerceOverviewBackend::new(
        pool.clone(),
        Arc::new(OverviewSession {
            reads: reads(pool, authorizer, policy, holding),
        }),
    ))
}

pub(crate) fn commerce_pricing_backend(
    pool: DatabasePool,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    holding: HoldingId,
) -> Arc<CommercePricingBackend> {
    Arc::new(CommercePricingBackend::new(
        pool.clone(),
        Arc::new(PricingSession {
            reads: reads(pool, authorizer, policy, holding),
        }),
    ))
}

fn bytes_of(body: Option<&Value>) -> Vec<u8> {
    body.map(|value| serde_json::to_vec(value).unwrap_or_default())
        .unwrap_or_default()
}

fn key_of(key: Option<&CommandKey>) -> Result<String, BusinessError> {
    key.map(|key| key.as_str().to_owned()).ok_or_else(|| {
        BusinessError::invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        )
    })
}

fn id_of(id: Option<&str>) -> Result<String, BusinessError> {
    id.map(str::to_owned)
        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))
}

pub(crate) struct PricingCommandsBackend<C> {
    sales: Arc<crate::sales::SalesBackend<C>>,
}

impl<C: Clock + Send + Sync + 'static> PricingCommandsBackend<C> {
    pub(crate) fn new(sales: Arc<crate::sales::SalesBackend<C>>) -> Self {
        Self { sales }
    }

    async fn run(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
        command: PriceListHttpCommand,
    ) -> Result<Value, BusinessError> {
        let reply = self
            .sales
            .execute(PriceListHttpRequest {
                host,
                holding_slug,
                headers,
                command,
            })
            .await?;
        Ok(reply.data)
    }
}

impl<C: Clock + Send + Sync + 'static> CommercePricingCommandsHttpBackend
    for PricingCommandsBackend<C>
{
    fn create<'a>(
        &'a self,
        request: CommercePricingCommandsHttpRequest<'a>,
    ) -> CommercePricingCommandsHttpFuture<'a, Value> {
        Box::pin(async move {
            let command = PriceListHttpCommand::Create {
                idempotency_key: key_of(request.key)?,
                input: parse_create(&bytes_of(request.body))?,
            };
            self.run(request.host, request.holding_slug, request.headers, command)
                .await
        })
    }

    fn update<'a>(
        &'a self,
        request: CommercePricingCommandsHttpRequest<'a>,
    ) -> CommercePricingCommandsHttpFuture<'a, Value> {
        Box::pin(async move {
            let command = PriceListHttpCommand::Update {
                price_list_id: id_of(request.id)?,
                idempotency_key: key_of(request.key)?,
                input: parse_update(&bytes_of(request.body))?,
            };
            self.run(request.host, request.holding_slug, request.headers, command)
                .await
        })
    }

    fn decide<'a>(
        &'a self,
        request: CommercePricingCommandsHttpRequest<'a>,
    ) -> CommercePricingCommandsHttpFuture<'a, Value> {
        Box::pin(async move {
            let command = PriceListHttpCommand::Decide {
                price_list_id: id_of(request.id)?,
                idempotency_key: key_of(request.key)?,
                input: parse_decision(&bytes_of(request.body))?,
            };
            self.run(request.host, request.holding_slug, request.headers, command)
                .await
        })
    }
}

pub(crate) struct NotificationsBackend {
    commands: Arc<dyn NotificationHttpBackend>,
    reconcile: Arc<dyn ReconcileHttpBackend>,
}

impl NotificationsBackend {
    pub(crate) fn new(
        commands: Arc<dyn NotificationHttpBackend>,
        reconcile: Arc<dyn ReconcileHttpBackend>,
    ) -> Self {
        Self {
            commands,
            reconcile,
        }
    }

    async fn run(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &erpx_platform_runtime_server::public::http_support::HeaderMap,
        key: String,
        command: NotificationHttpCommand,
    ) -> Result<Value, BusinessError> {
        let reply = self
            .commands
            .execute(NotificationHttpRequest {
                host,
                holding_slug,
                headers,
                idempotency_key: key,
                command,
            })
            .await?;
        Ok(reply.data)
    }
}

impl CommerceNotificationsHttpBackend for NotificationsBackend {
    fn notify<'a>(
        &'a self,
        request: CommerceNotificationsHttpRequest<'a>,
    ) -> CommerceNotificationsHttpFuture<'a, Value> {
        Box::pin(async move {
            let command = NotificationHttpCommand::Queue {
                fulfillment_id: id_of(request.id)?,
                input: parse_queue(&bytes_of(request.body))?,
            };
            self.run(
                request.host,
                request.holding_slug,
                request.headers,
                key_of(request.key)?,
                command,
            )
            .await
        })
    }

    fn update_settings<'a>(
        &'a self,
        request: CommerceNotificationsHttpRequest<'a>,
    ) -> CommerceNotificationsHttpFuture<'a, Value> {
        Box::pin(async move {
            let command = NotificationHttpCommand::Settings {
                input: parse_settings(&bytes_of(request.body))?,
            };
            self.run(
                request.host,
                request.holding_slug,
                request.headers,
                key_of(request.key)?,
                command,
            )
            .await
        })
    }

    fn retry<'a>(
        &'a self,
        request: CommerceNotificationsHttpRequest<'a>,
    ) -> CommerceNotificationsHttpFuture<'a, Value> {
        Box::pin(async move {
            let command = NotificationHttpCommand::Retry {
                notification_id: id_of(request.id)?,
                input: parse_retry(&bytes_of(request.body))?,
            };
            self.run(
                request.host,
                request.holding_slug,
                request.headers,
                key_of(request.key)?,
                command,
            )
            .await
        })
    }

    fn reconcile<'a>(
        &'a self,
        request: CommerceNotificationsHttpRequest<'a>,
    ) -> CommerceNotificationsHttpFuture<'a, Value> {
        Box::pin(async move {
            let reply = self
                .reconcile
                .execute(ReconcileHttpRequest {
                    host: request.host,
                    holding_slug: request.holding_slug,
                    headers: request.headers,
                    notification_id: id_of(request.id)?,
                    idempotency_key: key_of(request.key)?,
                    input: parse_input(&bytes_of(request.body))?,
                })
                .await?;
            Ok(reply.data)
        })
    }
}

pub fn commerce_read_execute_router(
    targets: Vec<(
        erpx_commerce_server::public::native_commerce_read_exec::CommerceReadTarget,
        DatabasePool,
    )>,
) -> Result<axum::Router, &'static str> {
    commerce_read_execute_router_with_session(targets, Arc::new(DenyCommerceReadSession))
}

pub fn commerce_read_execute_router_with_session(
    targets: Vec<(
        erpx_commerce_server::public::native_commerce_read_exec::CommerceReadTarget,
        DatabasePool,
    )>,
    session: Arc<dyn CommerceReadSessionPort>,
) -> Result<axum::Router, &'static str> {
    erpx_commerce_server::public::native_commerce_read_exec::router_for_holdings_with_session(
        targets, session,
    )
    .map_err(|_| "PRIVATE_API_COMMERCE_READ_EXECUTE_INVALID")
}

#[cfg(test)]
mod tests {
    use super::{
        CommerceReadSessionPort, DevelopmentCommerceReadSessionPort, HeaderMap,
        commerce_read_execute_router, commerce_read_execute_router_with_session,
        commerce_read_session, id_of, key_of,
    };
    use axum::Router;
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use erpx_commerce_server::public::native_commerce_read_exec::CommerceReadTarget;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, DatabasePool, PoolLimits, connect_pool_lazy,
    };
    use erpx_platform_shared_server::public::FailureKind;
    use tower::ServiceExt;

    fn pool() -> DatabasePool {
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:5432/postgres")
                .unwrap(),
            PoolLimits::default(),
        )
        .unwrap()
    }

    fn target() -> CommerceReadTarget {
        CommerceReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
        }
    }

    fn router() -> Router {
        commerce_read_execute_router(vec![(target(), pool())]).expect("router")
    }

    fn authorized_router() -> Router {
        commerce_read_execute_router_with_session(
            vec![(target(), pool())],
            commerce_read_session(true),
        )
        .expect("router")
    }

    async fn post(
        router: Router,
        uri: &str,
        host: Option<&str>,
        body: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        post_with_headers(router, uri, host, body, None).await
    }

    async fn post_authorized(
        router: Router,
        uri: &str,
        host: Option<&str>,
        body: serde_json::Value,
    ) -> (StatusCode, serde_json::Value) {
        post_with_headers(router, uri, host, body, Some(seeded_headers())).await
    }

    async fn post_with_headers(
        router: Router,
        uri: &str,
        host: Option<&str>,
        body: serde_json::Value,
        headers: Option<HeaderMap>,
    ) -> (StatusCode, serde_json::Value) {
        let mut builder = Request::builder()
            .method("POST")
            .uri(uri)
            .header("content-type", "application/json");
        if let Some(host) = host {
            builder = builder.header("host", host);
        }
        if let Some(headers) = headers {
            for (name, value) in headers.iter() {
                builder = builder.header(name.as_str(), value.as_bytes());
            }
        }
        let response = router
            .oneshot(builder.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        )
    }

    #[tokio::test]
    async fn read_execute_router_rejects_empty_duplicate_and_invalid_targets() {
        assert_eq!(
            commerce_read_execute_router(vec![])
                .map(|_| ())
                .unwrap_err(),
            "PRIVATE_API_COMMERCE_READ_EXECUTE_INVALID"
        );
        assert_eq!(
            commerce_read_execute_router(vec![(target(), pool()), (target(), pool())])
                .map(|_| ())
                .unwrap_err(),
            "PRIVATE_API_COMMERCE_READ_EXECUTE_INVALID"
        );
        let invalid = CommerceReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "Bad Slug".into(),
        };
        assert_eq!(
            commerce_read_execute_router(vec![(invalid, pool())])
                .map(|_| ())
                .unwrap_err(),
            "PRIVATE_API_COMMERCE_READ_EXECUTE_INVALID"
        );
    }

    #[tokio::test]
    async fn read_execute_refuses_unknown_host_slug_and_missing_host_with_not_found() {
        let (status, body) = post(
            router(),
            "/api/v1/holdings/other/commerce/read-execute",
            Some("acme.example.test"),
            serde_json::json!({"kind": "commerce_rd_settings_by_company", "values": ["company-1"]}),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert_eq!(body["data"], serde_json::Value::Null);
        let (status, body) = post(
            router(),
            "/api/v1/holdings/acme/commerce/read-execute",
            Some("other.example.test"),
            serde_json::json!({"kind": "commerce_rd_settings_by_company", "values": ["company-1"]}),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        let (status, body) = post(
            router(),
            "/api/v1/holdings/acme/commerce/read-execute",
            None,
            serde_json::json!({"kind": "commerce_rd_settings_by_company", "values": ["company-1"]}),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
    }

    #[tokio::test]
    async fn read_execute_rejects_caller_sql_and_query_in_rust() {
        let (status, body) = post_authorized(
            authorized_router(),
            "/api/v1/holdings/acme/commerce/read-execute",
            Some("acme.example.test"),
            serde_json::json!({"kind": "commerce_rd_settings_by_company", "values": ["company-1"], "sql": "SELECT 1"}),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["code"], "COMMERCE_READ_INVALID");
        assert_eq!(body["data"], serde_json::Value::Null);
        let (status, body) = post_authorized(
            authorized_router(),
            "/api/v1/holdings/acme/commerce/read-execute?kind=commerce_rd_settings_by_company",
            Some("acme.example.test"),
            serde_json::json!({"kind": "commerce_rd_settings_by_company", "values": ["company-1"]}),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["error"]["code"], "COMMERCE_READ_INVALID");
    }

    #[tokio::test]
    async fn read_execute_rejects_unknown_write_and_misbound_kinds_before_pool() {
        for body in [
            serde_json::json!({"kind": "commerce_rd_unknown", "values": []}),
            serde_json::json!({"kind": "commerce_write_attachment_order_version_step", "values": []}),
            serde_json::json!({"kind": "commerce_rd_settings_by_company", "values": []}),
            serde_json::json!({"kind": "commerce_rd_settings_by_company", "values": ["company-1", "extra"]}),
        ] {
            let (status, reply) = post_authorized(
                authorized_router(),
                "/api/v1/holdings/acme/commerce/read-execute",
                Some("acme.example.test"),
                body,
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(reply["error"]["code"], "COMMERCE_READ_INVALID");
            assert_eq!(reply["data"], serde_json::Value::Null);
        }
    }

    fn seeded_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            super::CONTEXT_COMPANY,
            axum::http::HeaderValue::from_static("acme-co"),
        );
        headers.insert(
            super::CONTEXT_USER,
            axum::http::HeaderValue::from_static("user-1"),
        );
        headers
    }

    #[tokio::test]
    async fn commerce_development_session_resolves_seeded_context() {
        let headers = seeded_headers();
        let actor = DevelopmentCommerceReadSessionPort
            .resolve("simulation.erpxbrowser.test", "simulation", &headers)
            .await
            .unwrap();
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.company_id, "acme-co");
        assert!(actor.commerce_read);
        assert!(actor.validate().is_ok());
    }

    #[tokio::test]
    async fn commerce_development_session_denies_missing_and_duplicate() {
        let port = DevelopmentCommerceReadSessionPort;
        let mut no_user = seeded_headers();
        no_user.remove(super::CONTEXT_USER);
        assert_eq!(
            port.resolve("simulation.erpxbrowser.test", "simulation", &no_user)
                .await
                .unwrap_err()
                .code,
            "COMMERCE_READ_SESSION_REQUIRED"
        );
        let mut no_company = seeded_headers();
        no_company.remove(super::CONTEXT_COMPANY);
        assert_eq!(
            port.resolve("simulation.erpxbrowser.test", "simulation", &no_company)
                .await
                .unwrap_err()
                .code,
            "COMMERCE_READ_SESSION_REQUIRED"
        );
        assert_eq!(
            port.resolve("simulation.erpxbrowser.test", "simulation", &HeaderMap::new())
                .await
                .unwrap_err()
                .code,
            "COMMERCE_READ_SESSION_REQUIRED"
        );
        let mut duplicate = seeded_headers();
        duplicate.append(
            super::CONTEXT_USER,
            axum::http::HeaderValue::from_static("user-2"),
        );
        assert_eq!(
            port.resolve("simulation.erpxbrowser.test", "simulation", &duplicate)
                .await
                .unwrap_err()
                .code,
            "COMMERCE_READ_SESSION_REQUIRED"
        );
        let headers = seeded_headers();
        assert_eq!(
            port.resolve("", "other", &headers).await.unwrap_err().code,
            "COMMERCE_READ_SESSION_REQUIRED"
        );
    }

    #[tokio::test]
    async fn commerce_read_session_selector_denies_outside_test_and_development() {
        let headers = seeded_headers();
        assert_eq!(
            commerce_read_session(false)
                .resolve("simulation.erpxbrowser.test", "simulation", &headers)
                .await
                .unwrap_err()
                .code,
            "COMMERCE_READ_SESSION_REQUIRED"
        );
        assert!(
            commerce_read_session(true)
                .resolve("simulation.erpxbrowser.test", "simulation", &headers)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn read_execute_development_session_gates_before_body_and_passes_seeded_headers() {
        let dev_router = commerce_read_execute_router_with_session(
            vec![(
                CommerceReadTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                },
                pool(),
            )],
            commerce_read_session(true),
        )
        .expect("router");
        let build = |headers: HeaderMap| {
            let mut builder = Request::builder()
                .method("POST")
                .uri("/api/v1/holdings/acme/commerce/read-execute")
                .header("content-type", "application/json")
                .header("host", "acme.example.test");
            for (name, value) in headers.iter() {
                builder = builder.header(name.as_str(), value.as_bytes());
            }
            builder
                .body(Body::from(
                    serde_json::json!({"kind": "commerce_rd_settings_by_company", "values": ["company-1"], "sql": "SELECT 1"})
                        .to_string(),
                ))
                .unwrap()
        };
        let denied = dev_router
            .clone()
            .oneshot(build(HeaderMap::new()))
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
        let bytes = to_bytes(denied.into_body(), 8192).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"]["code"], "COMMERCE_READ_SESSION_REQUIRED");
        let seeded = dev_router.oneshot(build(seeded_headers())).await.unwrap();
        assert_eq!(seeded.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = to_bytes(seeded.into_body(), 8192).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"]["code"], "COMMERCE_READ_INVALID");
    }

    #[test]
    fn missing_id_is_not_found_and_missing_key_is_invalid() {
        let error = id_of(None).unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(id_of(Some("row-1")).unwrap(), "row-1");
        let error = key_of(None).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "COMMAND_KEY_REQUIRED");
    }
}
