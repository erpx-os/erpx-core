use crate::graph_event::{Delivery, EventSubscription, EventSubscriptions, OwnerEvent};
use erpx_billing_server::public::beta_webhook_http::verify_beta_stripe_signature;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Request, Response, Router, State,
    StatusCode, header, post, to_bytes,
};
use erpx_platform_runtime_server::public::postgres::{
    PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind};
use erpx_workflow_server::public::graph_run::PgGraphRunStore;
use serde_json::json;
use sqlx::PgConnection;
use std::{
    collections::HashMap, future::Future, pin::Pin,
    sync::{Arc, Mutex},
};

type Error = PgTransactionError<BusinessError>;

pub const MAX_BODY: usize = 256_000;
pub const SKEW_MS: u64 = 300_000;
pub const SIGNATURE_HEADER: &str = "x-graph-signature";
pub const ROUTE: &str = "/api/v1/graph/webhooks";

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_WEBHOOK_INVALID",
        "The graph webhook delivery is invalid.",
    )
}

fn secret_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_WEBHOOK_SECRET_REQUIRED",
        "The graph webhook signing secret is not configured.",
    )
}

fn event_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "GRAPH_WEBHOOK_EVENT_CONFLICT",
        "The graph webhook event id was already delivered with different content.",
    )
}

fn event_content(event: &OwnerEvent) -> (String, String, String) {
    (
        event.event_type.clone(),
        event.company.as_str().to_owned(),
        event.product.clone(),
    )
}

fn subscriptions_required() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_WEBHOOK_SUBSCRIPTIONS_REQUIRED",
        "Trusted per-scope graph webhook subscriptions are required.",
    )
}

pub struct GraphWebhookSecret(String);

impl std::fmt::Debug for GraphWebhookSecret {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("GraphWebhookSecret(<redacted>)")
    }
}

impl GraphWebhookSecret {
    pub fn new(value: String) -> Result<Self, BusinessError> {
        if value.trim().is_empty() {
            return Err(secret_required());
        }
        if value.chars().count() > 512 || value.chars().any(char::is_control) {
            return Err(invalid());
        }
        Ok(Self(value))
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

fn too_large() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_WEBHOOK_TOO_LARGE",
        "The graph webhook delivery is too large.",
    )
}

fn stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "GRAPH_WEBHOOK_STALE",
        "The graph webhook delivery is stale.",
    )
}

fn signature_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "GRAPH_WEBHOOK_SIGNATURE_INVALID",
        "The graph webhook signature is invalid.",
    )
}

fn timestamp_ms(header: &str) -> Option<i64> {
    for part in header.split(',') {
        if let Some(value) = part.strip_prefix("t=") {
            if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }
            return value.parse::<i64>().ok()?.checked_mul(1000);
        }
    }
    None
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WebhookEvent {
    id: String,
    event_type: String,
    company: String,
    product: String,
}

fn parse_event(raw: &str) -> Result<OwnerEvent, BusinessError> {
    let parsed: WebhookEvent = serde_json::from_str(raw).map_err(|_| invalid())?;
    let event = OwnerEvent {
        id: parsed.id,
        event_type: parsed.event_type,
        company: CompanyId::new(parsed.company).map_err(|_| invalid())?,
        product: parsed.product,
    };
    event.validate().map_err(|_| invalid())?;
    Ok(event)
}

struct SeenEntry {
    content: (String, String, String),
    generation: u64,
    committed: bool,
}

struct Seen {
    entries: HashMap<String, SeenEntry>,
    next: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Claim {
    generation: u64,
    owner: bool,
}

pub struct GraphWebhook {
    secret: GraphWebhookSecret,
    max_body: usize,
    skew_ms: u64,
    subscriptions: EventSubscriptions,
    seen: Mutex<Seen>,
}

pub struct GraphWebhookConfig {
    secret: GraphWebhookSecret,
    subscriptions: EventSubscriptions,
    max_body: usize,
    skew_ms: u64,
}

impl std::fmt::Debug for GraphWebhookConfig {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GraphWebhookConfig")
            .field("secret", &"<redacted>")
            .field("subscriptions", &self.subscriptions)
            .field("max_body", &self.max_body)
            .field("skew_ms", &self.skew_ms)
            .finish()
    }
}

impl GraphWebhookConfig {
    pub fn new(
        secret: GraphWebhookSecret,
        bindings: Vec<EventSubscription>,
    ) -> Result<Self, BusinessError> {
        Self::with_limits(secret, bindings, MAX_BODY, SKEW_MS)
    }

    pub fn with_limits(
        secret: GraphWebhookSecret,
        bindings: Vec<EventSubscription>,
        max_body: usize,
        skew_ms: u64,
    ) -> Result<Self, BusinessError> {
        if bindings.is_empty() {
            return Err(subscriptions_required());
        }
        if max_body == 0 || max_body > MAX_BODY || skew_ms == 0 || skew_ms > SKEW_MS {
            return Err(invalid());
        }
        let subscriptions = EventSubscriptions::new(bindings)?;
        Ok(Self {
            secret,
            subscriptions,
            max_body,
            skew_ms,
        })
    }

    pub fn into_webhook(self) -> Result<Arc<GraphWebhook>, BusinessError> {
        Ok(Arc::new(GraphWebhook {
            secret: self.secret,
            max_body: self.max_body,
            skew_ms: self.skew_ms,
            subscriptions: self.subscriptions,
            seen: Mutex::new(Seen {
                entries: HashMap::new(),
                next: 0,
            }),
        }))
    }
}

impl std::fmt::Debug for GraphWebhook {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GraphWebhook")
            .field("secret", &"<redacted>")
            .field("max_body", &self.max_body)
            .field("skew_ms", &self.skew_ms)
            .finish()
    }
}

impl GraphWebhook {
    pub fn new(secret: String, subscriptions: EventSubscriptions) -> Result<Self, BusinessError> {
        Self::with_limits(secret, subscriptions, MAX_BODY, SKEW_MS)
    }

    pub fn with_limits(
        secret: String,
        subscriptions: EventSubscriptions,
        max_body: usize,
        skew_ms: u64,
    ) -> Result<Self, BusinessError> {
        let secret = GraphWebhookSecret::new(secret)?;
        if max_body == 0 || max_body > MAX_BODY || skew_ms == 0 || skew_ms > SKEW_MS {
            return Err(invalid());
        }
        Ok(Self {
            secret,
            max_body,
            skew_ms,
            subscriptions,
            seen: Mutex::new(Seen {
                entries: HashMap::new(),
                next: 0,
            }),
        })
    }

    fn claim(&self, event: &OwnerEvent) -> Result<Claim, BusinessError> {
        let content = event_content(event);
        let mut seen = self.seen.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(entry) = seen.entries.get(&event.id) {
            if entry.content != content {
                return Err(event_conflict());
            }
            return Ok(Claim {
                generation: entry.generation,
                owner: false,
            });
        }
        seen.next = seen.next.wrapping_add(1);
        if seen.next == 0 {
            seen.next = 1;
        }
        let generation = seen.next;
        seen.entries.insert(
            event.id.clone(),
            SeenEntry {
                content,
                generation,
                committed: false,
            },
        );
        Ok(Claim {
            generation,
            owner: true,
        })
    }

    fn commit(&self, event: &OwnerEvent, claim: Claim) {
        let content = event_content(event);
        let mut seen = self.seen.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(entry) = seen.entries.get_mut(&event.id) {
            if entry.generation == claim.generation
                && entry.content == content
                && !entry.committed
            {
                entry.committed = true;
            }
        }
    }

    fn forget(&self, event: &OwnerEvent, claim: Claim) {
        if !claim.owner {
            return;
        }
        let content = event_content(event);
        let mut seen = self.seen.lock().unwrap_or_else(|error| error.into_inner());
        if matches!(
            seen.entries.get(&event.id),
            Some(entry)
                if entry.generation == claim.generation
                    && entry.content == content
                    && !entry.committed
        ) {
            seen.entries.remove(&event.id);
        }
    }

    fn authenticate(
        &self,
        signature: Option<&str>,
        body: &[u8],
        now_ms: i64,
    ) -> Result<OwnerEvent, BusinessError> {
        if now_ms <= 0 || body.is_empty() {
            return Err(invalid());
        }
        if body.len() > self.max_body {
            return Err(too_large());
        }
        let header = signature
            .filter(|value| !value.is_empty())
            .ok_or_else(signature_invalid)?;
        let raw = std::str::from_utf8(body).map_err(|_| signature_invalid())?;
        let stamp = timestamp_ms(header).ok_or_else(signature_invalid)?;
        if now_ms.abs_diff(stamp) > self.skew_ms {
            return Err(stale());
        }
        if !verify_beta_stripe_signature(raw, Some(header), self.secret.as_str(), now_ms) {
            return Err(signature_invalid());
        }
        let event = parse_event(raw)?;
        Ok(event)
    }

    pub fn verify(
        &self,
        signature: Option<&str>,
        body: &[u8],
        now_ms: i64,
    ) -> Result<OwnerEvent, BusinessError> {
        let event = self.authenticate(signature, body, now_ms)?;
        self.subscriptions.resolve(&event)?;
        Ok(event)
    }

    pub async fn deliver(
        &self,
        store: &PgGraphRunStore,
        connection: &mut PgConnection,
        signature: Option<&str>,
        body: &[u8],
        now_ms: i64,
    ) -> Result<Delivery, Error> {
        let event = self.authenticate(signature, body, now_ms)?;
        let claim = self.claim(&event)?;
        match self
            .subscriptions
            .deliver(store, connection, &event, now_ms)
            .await
        {
            Ok(delivery) => {
                self.commit(&event, claim);
                Ok(delivery)
            }
            Err(error) => {
                self.forget(&event, claim);
                Err(error)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphWebhookOutcome {
    Started,
    Replayed,
}

pub type GraphWebhookFuture<'a> =
    Pin<Box<dyn Future<Output = Result<GraphWebhookOutcome, Error>> + Send + 'a>>;

pub trait GraphWebhookSink: Send + Sync {
    fn deliver<'a>(&'a self, event: &'a OwnerEvent, now_ms: i64) -> GraphWebhookFuture<'a>;
}

pub struct PgGraphWebhookSink {
    unit: PgUnitOfWork,
    webhook: Arc<GraphWebhook>,
    store: PgGraphRunStore,
}

impl PgGraphWebhookSink {
    pub fn new(unit: PgUnitOfWork, webhook: Arc<GraphWebhook>, store: PgGraphRunStore) -> Self {
        Self {
            unit,
            webhook,
            store,
        }
    }
}

impl GraphWebhookSink for PgGraphWebhookSink {
    fn deliver<'a>(&'a self, event: &'a OwnerEvent, now_ms: i64) -> GraphWebhookFuture<'a> {
        let unit = self.unit.clone();
        let webhook = self.webhook.clone();
        let store = self.store;
        let event = event.clone();
        Box::pin(async move {
            let claim = match webhook.claim(&event) {
                Ok(claim) => claim,
                Err(error) => return Err(error.into()),
            };
            if let Err(error) = webhook.subscriptions.resolve(&event) {
                webhook.forget(&event, claim);
                return Err(error.into());
            }
            let kept = webhook.clone();
            let seen_event = event.clone();
            let result = unit
                .run::<GraphWebhookOutcome, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let webhook = webhook.clone();
                        let event = event.clone();
                        Box::pin(async move {
                            match webhook
                                .subscriptions
                                .deliver(&store, connection, &event, now_ms)
                                .await?
                            {
                                Delivery::Started(_) => Ok(GraphWebhookOutcome::Started),
                                Delivery::Replayed(_) => Ok(GraphWebhookOutcome::Replayed),
                            }
                        })
                    },
                )
                .await;
            if result.is_ok() {
                kept.commit(&seen_event, claim);
            } else {
                kept.forget(&seen_event, claim);
            }
            result
        })
    }
}

struct GraphWebhookHttpState {
    webhook: Arc<GraphWebhook>,
    sink: Arc<dyn GraphWebhookSink>,
    clock: Arc<dyn Clock + Send + Sync>,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "GRAPH_WEBHOOK_UNAVAILABLE",
        "The graph webhook delivery is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn secured(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn failure(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput if error.code == "GRAPH_WEBHOOK_TOO_LARGE" => {
            StatusCode::PAYLOAD_TOO_LARGE
        }
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    secured(
        (
            status,
            Json(json!({"error": {"code": error.code, "message": error.message}})),
        )
            .into_response(),
    )
}

impl GraphWebhookHttpState {
    async fn handle(&self, headers: &HeaderMap, body: &[u8]) -> Response {
        match self.inner(headers, body).await {
            Ok((id, GraphWebhookOutcome::Started)) => secured(
                (
                    StatusCode::ACCEPTED,
                    Json(json!({"id": id, "delivery": "started"})),
                )
                    .into_response(),
            ),
            Ok((id, GraphWebhookOutcome::Replayed)) => secured(
                (
                    StatusCode::OK,
                    Json(json!({"id": id, "delivery": "replayed"})),
                )
                    .into_response(),
            ),
            Err(error) => failure(error),
        }
    }

    async fn inner(
        &self,
        headers: &HeaderMap,
        body: &[u8],
    ) -> Result<(String, GraphWebhookOutcome), BusinessError> {
        if body.len() > self.webhook.max_body {
            return Err(too_large());
        }
        let mut values = headers
            .get_all(HeaderName::from_static(SIGNATURE_HEADER))
            .iter();
        let signature = values.next().ok_or_else(signature_invalid)?;
        if values.next().is_some() {
            return Err(signature_invalid());
        }
        let signature = signature.to_str().map_err(|_| signature_invalid())?;
        let now_ms = self.clock.now().get();
        let event = self.webhook.authenticate(Some(signature), body, now_ms)?;
        let claim = self.webhook.claim(&event)?;
        if let Err(error) = self.webhook.subscriptions.resolve(&event) {
            self.webhook.forget(&event, claim);
            return Err(error);
        }
        let outcome = match self.sink.deliver(&event, now_ms).await {
            Ok(outcome) => {
                self.webhook.commit(&event, claim);
                outcome
            }
            Err(error) => {
                self.webhook.forget(&event, claim);
                return Err(business(error));
            }
        };
        Ok((event.id, outcome))
    }
}

async fn webhook_handler(
    State(state): State<Arc<GraphWebhookHttpState>>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = match to_bytes(body, state.webhook.max_body).await {
        Ok(bytes) => bytes,
        Err(_) => return failure(too_large()),
    };
    state.handle(&parts.headers, &bytes).await
}

pub fn graph_webhook_router(
    webhook: Arc<GraphWebhook>,
    sink: Arc<dyn GraphWebhookSink>,
    clock: Arc<dyn Clock + Send + Sync>,
) -> Router {
    Router::new()
        .route(ROUTE, post(webhook_handler))
        .with_state(Arc::new(GraphWebhookHttpState {
            webhook,
            sink,
            clock,
        }))
}

pub fn graph_webhook_configured_router(
    config: GraphWebhookConfig,
    sink: Arc<dyn GraphWebhookSink>,
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<Router, BusinessError> {
    Ok(graph_webhook_router(config.into_webhook()?, sink, clock))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph_event::{EventSubscription, plan};

    const SECRET: &str = "whsec_graph_test_secret";
    const NOW_MS: i64 = 1_700_000_000_000;
    const BODY: &str = r#"{"id":"evt-1","event_type":"finance.invoice.paid","company":"company-1","product":"finance"}"#;

    fn subscription() -> EventSubscription {
        EventSubscription {
            id: "invoice-paid".into(),
            event_type: "finance.invoice.paid".into(),
            company: CompanyId::new("company-1").unwrap(),
            product: "finance".into(),
            workflow: "approve".into(),
            start_node: "s".into(),
        }
    }

    fn registry() -> EventSubscriptions {
        EventSubscriptions::new(vec![subscription()]).unwrap()
    }

    fn webhook() -> GraphWebhook {
        GraphWebhook::new(SECRET.into(), registry()).unwrap()
    }

    fn sign(secret: &str, time: &str, body: &str) -> String {
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret.as_bytes());
        let mac = ring::hmac::sign(&key, format!("{time}.{body}").as_bytes());
        let hex: String = mac
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        format!("t={time},v1={hex}")
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    #[test]
    fn valid_delivery_verifies_and_plans_deterministic_run() {
        let header = sign(SECRET, "1700000000", BODY);
        let event = webhook()
            .verify(Some(&header), BODY.as_bytes(), NOW_MS)
            .unwrap();
        assert_eq!(event.id, "evt-1");
        assert_eq!(event.event_type, "finance.invoice.paid");
        assert_eq!(event.company, CompanyId::new("company-1").unwrap());
        assert_eq!(event.product, "finance");
        let planned = plan(&subscription(), &event).unwrap();
        assert_eq!(planned.run_key.len(), 68);
        let again = webhook()
            .verify(Some(&header), BODY.as_bytes(), NOW_MS)
            .unwrap();
        assert_eq!(plan(&subscription(), &again).unwrap(), planned);
    }

    #[test]
    fn stale_delivery_rejected_at_skew_boundary() {
        let boundary = sign(SECRET, "1699999700", BODY);
        assert!(
            webhook()
                .verify(Some(&boundary), BODY.as_bytes(), NOW_MS)
                .is_ok()
        );
        for time in ["1699999699", "1700000301"] {
            let header = sign(SECRET, time, BODY);
            let error = webhook()
                .verify(Some(&header), BODY.as_bytes(), NOW_MS)
                .unwrap_err();
            assert_eq!(error.code, "GRAPH_WEBHOOK_STALE", "t={time}");
            assert_eq!(error.kind, FailureKind::Unauthenticated, "t={time}");
        }
    }

    #[test]
    fn timestamp_overflow_rejected_and_skew_boundary_uses_millis() {
        for time in [
            "9223372036854775807",
            "9223372036854775808",
            "99999999999999999999999999999",
        ] {
            let header = sign(SECRET, time, BODY);
            assert_eq!(
                code(webhook().verify(Some(&header), BODY.as_bytes(), NOW_MS)),
                "GRAPH_WEBHOOK_SIGNATURE_INVALID",
                "t={time}"
            );
        }
        let far_future = sign(SECRET, "17000000000", BODY);
        assert_eq!(
            code(webhook().verify(Some(&far_future), BODY.as_bytes(), NOW_MS)),
            "GRAPH_WEBHOOK_STALE"
        );
        let boundary = sign(SECRET, "1699999700", BODY);
        assert_eq!(
            code(webhook().verify(Some(&boundary), BODY.as_bytes(), NOW_MS + 1)),
            "GRAPH_WEBHOOK_STALE"
        );
        let inside = sign(SECRET, "1699999701", BODY);
        assert!(webhook().verify(Some(&inside), BODY.as_bytes(), NOW_MS + 1).is_ok());
        let future_boundary = sign(SECRET, "1700000300", BODY);
        assert!(webhook()
            .verify(Some(&future_boundary), BODY.as_bytes(), NOW_MS)
            .is_ok());
    }

    #[test]
    fn tampered_delivery_rejected() {
        let tampered = BODY.replace("evt-1", "evt-2");
        let header = sign(SECRET, "1700000000", BODY);
        assert_eq!(
            code(webhook().verify(Some(&header), tampered.as_bytes(), NOW_MS)),
            "GRAPH_WEBHOOK_SIGNATURE_INVALID"
        );
        let mut forged = sign(SECRET, "1700000000", BODY);
        forged.replace_range(
            forged.len() - 1..,
            if forged.ends_with('0') { "1" } else { "0" },
        );
        assert_eq!(
            code(webhook().verify(Some(&forged), BODY.as_bytes(), NOW_MS)),
            "GRAPH_WEBHOOK_SIGNATURE_INVALID"
        );
        assert_eq!(
            code(webhook().verify(None, BODY.as_bytes(), NOW_MS)),
            "GRAPH_WEBHOOK_SIGNATURE_INVALID"
        );
    }

    #[test]
    fn unauthorized_scope_rejected_after_valid_signature() {
        let foreign = BODY.replace("company-1", "company-2");
        let header = sign(SECRET, "1700000000", &foreign);
        let error = webhook()
            .verify(Some(&header), foreign.as_bytes(), NOW_MS)
            .unwrap_err();
        assert_eq!(error.code, "GRAPH_EVENT_SCOPE_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let unknown = BODY.replace("finance.invoice.paid", "finance.invoice.issued");
        let header = sign(SECRET, "1700000000", &unknown);
        assert_eq!(
            code(webhook().verify(Some(&header), unknown.as_bytes(), NOW_MS)),
            "GRAPH_EVENT_SUBSCRIPTION_NOT_FOUND"
        );
    }

    #[test]
    fn oversize_rejected_before_signature() {
        let limited = GraphWebhook::with_limits(SECRET.into(), registry(), 64, SKEW_MS).unwrap();
        let body = "x".repeat(65);
        let header = sign(SECRET, "1700000000", &body);
        assert_eq!(
            code(limited.verify(Some(&header), body.as_bytes(), NOW_MS)),
            "GRAPH_WEBHOOK_TOO_LARGE"
        );
        let oversized = vec![b'x'; MAX_BODY + 1];
        assert_eq!(
            code(webhook().verify(None, &oversized, NOW_MS)),
            "GRAPH_WEBHOOK_TOO_LARGE"
        );
    }

    #[test]
    fn malformed_signed_payload_rejected() {
        let header = sign(SECRET, "1700000000", "{nope");
        assert_eq!(
            code(webhook().verify(Some(&header), b"{nope", NOW_MS)),
            "GRAPH_WEBHOOK_INVALID"
        );
    }

    #[test]
    fn config_rejects_empty_secret_and_zero_limit() {
        assert_eq!(
            code(GraphWebhook::new(String::new(), registry())),
            "GRAPH_WEBHOOK_SECRET_REQUIRED"
        );
        assert_eq!(
            code(GraphWebhook::with_limits(
                SECRET.into(),
                registry(),
                0,
                SKEW_MS
            )),
            "GRAPH_WEBHOOK_INVALID"
        );
    }

    #[test]
    fn config_rejects_skew_outside_owner_tolerance() {
        assert_eq!(
            code(GraphWebhook::with_limits(
                SECRET.into(),
                registry(),
                MAX_BODY,
                0
            )),
            "GRAPH_WEBHOOK_INVALID"
        );
        assert_eq!(
            code(GraphWebhook::with_limits(
                SECRET.into(),
                registry(),
                MAX_BODY,
                SKEW_MS + 1
            )),
            "GRAPH_WEBHOOK_INVALID"
        );
    }

    #[test]
    fn config_rejects_body_limit_above_owner_cap() {
        assert_eq!(
            code(GraphWebhook::with_limits(
                SECRET.into(),
                registry(),
                MAX_BODY + 1,
                SKEW_MS
            )),
            "GRAPH_WEBHOOK_INVALID"
        );
    }

    #[test]
    fn debug_redacts_secret() {
        let rendered = format!("{:?}", webhook());
        assert!(!rendered.contains(SECRET));
        assert!(rendered.contains("<redacted>"));
    }

    #[test]
    fn config_rejects_empty_bindings_without_default_grant() {
        assert_eq!(
            code(GraphWebhookConfig::new(
                GraphWebhookSecret::new(SECRET.into()).unwrap(),
                vec![]
            )),
            "GRAPH_WEBHOOK_SUBSCRIPTIONS_REQUIRED"
        );
    }

    #[test]
    fn config_rejects_blank_secret() {
        for value in ["", " ", "\t"] {
            assert_eq!(
                code(GraphWebhookSecret::new(value.into())),
                "GRAPH_WEBHOOK_SECRET_REQUIRED",
                "value={value:?}"
            );
        }
        assert_eq!(
            code(GraphWebhookSecret::new("a\tb".into())),
            "GRAPH_WEBHOOK_INVALID"
        );
    }

    #[test]
    fn config_rejects_ambiguous_duplicate_scope() {
        let mut copy = subscription();
        copy.id = "invoice-paid-copy".into();
        copy.workflow = "other".into();
        assert_eq!(
            code(GraphWebhookConfig::new(
                GraphWebhookSecret::new(SECRET.into()).unwrap(),
                vec![subscription(), copy]
            )),
            "GRAPH_EVENT_SUBSCRIPTION_CONFLICT"
        );
    }

    #[test]
    fn config_debug_redacts_secret() {
        let config = GraphWebhookConfig::new(
            GraphWebhookSecret::new(SECRET.into()).unwrap(),
            vec![subscription()],
        )
        .unwrap();
        let rendered = format!("{config:?}");
        assert!(!rendered.contains(SECRET), "rendered={rendered}");
        assert!(rendered.contains("<redacted>"), "rendered={rendered}");
    }

    #[test]
    fn unknown_or_duplicate_payload_field_rejected() {
        let extra = r#"{"id":"evt-1","event_type":"finance.invoice.paid","company":"company-1","product":"finance","extra":"x"}"#;
        let header = sign(SECRET, "1700000000", extra);
        assert_eq!(
            code(webhook().verify(Some(&header), extra.as_bytes(), NOW_MS)),
            "GRAPH_WEBHOOK_INVALID"
        );
        let duplicate = r#"{"id":"evt-1","id":"evt-2","event_type":"finance.invoice.paid","company":"company-1","product":"finance"}"#;
        let header = sign(SECRET, "1700000000", duplicate);
        assert_eq!(
            code(webhook().verify(Some(&header), duplicate.as_bytes(), NOW_MS)),
            "GRAPH_WEBHOOK_INVALID"
        );
    }

    #[test]
    fn malformed_signed_fields_rejected() {
        let bodies = [
            r#"{"id":"evt-1","event_type":"finance.invoice.paid","company":"company-1"}"#.to_string(),
            r#"{"id":123,"event_type":"finance.invoice.paid","company":"company-1","product":"finance"}"#.to_string(),
            r#"{"id":"evt-1","event_type":"finance.invoice.paid","company":null,"product":"finance"}"#.to_string(),
            r#"{"id":"","event_type":"finance.invoice.paid","company":"company-1","product":"finance"}"#.to_string(),
            r#"{"id":"evt-1","event_type":"","company":"company-1","product":"finance"}"#.to_string(),
            r#"{"id":"evt-1","event_type":"finance.invoice.paid","company":"company-1","product":""}"#.to_string(),
            r#"{"id":"evt-1","event_type":"finance.invoice.paid","company":"company-1","product":"fin\u0001ance"}"#.to_string(),
            r#"{"id":"evt-1","event_type":"finance.invoice.paid","company":"company-1","product":"finance"}x"#.to_string(),
            "[]".to_string(),
            format!(
                r#"{{"id":"{}","event_type":"finance.invoice.paid","company":"company-1","product":"finance"}}"#,
                "x".repeat(201)
            ),
        ];
        for body in &bodies {
            let header = sign(SECRET, "1700000000", body);
            assert_eq!(
                code(webhook().verify(Some(&header), body.as_bytes(), NOW_MS)),
                "GRAPH_WEBHOOK_INVALID",
                "body={body}"
            );
        }
    }

    #[test]
    fn untrusted_header_and_encoding_rejected() {
        assert_eq!(
            code(webhook().verify(Some(""), BODY.as_bytes(), NOW_MS)),
            "GRAPH_WEBHOOK_SIGNATURE_INVALID"
        );
        assert_eq!(
            code(webhook().verify(Some(" "), BODY.as_bytes(), NOW_MS)),
            "GRAPH_WEBHOOK_SIGNATURE_INVALID"
        );
        let bad_first = format!("t=bad,{}", sign(SECRET, "1700000000", BODY));
        assert_eq!(
            code(webhook().verify(Some(&bad_first), BODY.as_bytes(), NOW_MS)),
            "GRAPH_WEBHOOK_SIGNATURE_INVALID"
        );
        let header = sign(SECRET, "1700000000", BODY);
        assert_eq!(
            code(webhook().verify(Some(&header), &[0xff, 0xfe], NOW_MS)),
            "GRAPH_WEBHOOK_SIGNATURE_INVALID"
        );
    }

    use axum::body::Body as HttpBody;
    use axum::http::Request as HttpRequest;
    use erpx_platform_shared_server::public::TimestampMillis;
    use tower::ServiceExt;

    struct MutableClock(std::sync::Mutex<i64>);

    impl MutableClock {
        fn new(now_ms: i64) -> Self {
            Self(std::sync::Mutex::new(now_ms))
        }

        fn set(&self, now_ms: i64) {
            *self.0.lock().unwrap() = now_ms;
        }
    }

    impl Clock for MutableClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(*self.0.lock().unwrap())
        }
    }

    struct FakeSink {
        calls: std::sync::Mutex<Vec<String>>,
    }

    impl FakeSink {
        fn new() -> Self {
            Self {
                calls: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn ids(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl GraphWebhookSink for FakeSink {
        fn deliver<'a>(&'a self, event: &'a OwnerEvent, _now_ms: i64) -> GraphWebhookFuture<'a> {
            Box::pin(async move {
                let mut calls = self.calls.lock().unwrap();
                let outcome = if calls.iter().any(|id| id == &event.id) {
                    GraphWebhookOutcome::Replayed
                } else {
                    GraphWebhookOutcome::Started
                };
                calls.push(event.id.clone());
                Ok(outcome)
            })
        }
    }

    fn app(webhook: GraphWebhook, clock: Arc<MutableClock>) -> (Router, Arc<FakeSink>) {
        let sink = Arc::new(FakeSink::new());
        let sink_port: Arc<dyn GraphWebhookSink> = sink.clone();
        (
            graph_webhook_router(Arc::new(webhook), sink_port, clock),
            sink,
        )
    }

    async fn call(
        app: Router,
        headers: &[(&str, String)],
        body: &str,
    ) -> (StatusCode, String) {
        let mut builder = HttpRequest::builder()
            .method(axum::http::Method::POST)
            .uri(ROUTE);
        for (name, value) in headers {
            builder = builder.header(*name, value.clone());
        }
        let request = builder.body(HttpBody::from(body.to_owned())).unwrap();
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn http_valid_delivery_started_then_duplicate_replayed() {
        let clock = Arc::new(MutableClock::new(NOW_MS));
        let (app, sink) = app(webhook(), clock);
        let header = sign(SECRET, "1700000000", BODY);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, header.clone())], BODY).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        assert!(body.contains("\"id\":\"evt-1\""), "body={body}");
        assert!(body.contains("\"delivery\":\"started\""), "body={body}");
        assert!(!body.contains(SECRET), "body={body}");
        let (status, body) = call(app, &[(SIGNATURE_HEADER, header)], BODY).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("\"delivery\":\"replayed\""), "body={body}");
        assert_eq!(sink.ids(), vec!["evt-1".to_owned(), "evt-1".to_owned()]);
    }

    #[tokio::test]
    async fn http_stale_signature_rejected_until_fresh_retry() {
        let clock = Arc::new(MutableClock::new(NOW_MS));
        let (app, sink) = app(webhook(), clock.clone());
        let stale = sign(SECRET, "1699999699", BODY);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, stale)], BODY).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(body.contains("GRAPH_WEBHOOK_STALE"), "body={body}");
        assert!(sink.ids().is_empty());
        clock.set(NOW_MS + SKEW_MS as i64 + 1);
        let old = sign(SECRET, "1700000000", BODY);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, old)], BODY).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(body.contains("GRAPH_WEBHOOK_STALE"), "body={body}");
        assert!(sink.ids().is_empty());
        let fresh = sign(SECRET, "1700000300", BODY);
        let (status, body) = call(app, &[(SIGNATURE_HEADER, fresh)], BODY).await;
        assert_eq!(status, StatusCode::ACCEPTED, "body={body}");
        assert_eq!(sink.ids(), vec!["evt-1".to_owned()]);
    }

    #[tokio::test]
    async fn http_expired_replay_after_valid_delivery_rejected_without_sink() {
        let clock = Arc::new(MutableClock::new(NOW_MS));
        let (app, sink) = app(webhook(), clock.clone());
        let header = sign(SECRET, "1700000000", BODY);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, header.clone())], BODY).await;
        assert_eq!(status, StatusCode::ACCEPTED, "body={body}");
        assert_eq!(sink.ids(), vec!["evt-1".to_owned()]);
        clock.set(NOW_MS + SKEW_MS as i64);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, header.clone())], BODY).await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert!(body.contains("\"delivery\":\"replayed\""), "body={body}");
        assert_eq!(
            sink.ids(),
            vec!["evt-1".to_owned(), "evt-1".to_owned()]
        );
        clock.set(NOW_MS + SKEW_MS as i64 + 1);
        let (status, body) = call(app, &[(SIGNATURE_HEADER, header)], BODY).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "body={body}");
        assert!(body.contains("GRAPH_WEBHOOK_STALE"), "body={body}");
        assert_eq!(
            sink.ids(),
            vec!["evt-1".to_owned(), "evt-1".to_owned()]
        );
    }

    #[tokio::test]
    async fn http_malformed_unsigned_and_duplicate_header_rejected() {
        let clock = Arc::new(MutableClock::new(NOW_MS));
        let (app, sink) = app(webhook(), clock);
        let bad = sign(SECRET, "1700000000", "{nope");
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, bad)], "{nope").await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body.contains("GRAPH_WEBHOOK_INVALID"), "body={body}");
        assert!(!body.contains(SECRET), "body={body}");
        let (status, body) = call(app.clone(), &[], BODY).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(
            body.contains("GRAPH_WEBHOOK_SIGNATURE_INVALID"),
            "body={body}"
        );
        let header = sign(SECRET, "1700000000", BODY);
        let (status, body) = call(
            app,
            &[
                (SIGNATURE_HEADER, header.clone()),
                (SIGNATURE_HEADER, header),
            ],
            BODY,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(
            body.contains("GRAPH_WEBHOOK_SIGNATURE_INVALID"),
            "body={body}"
        );
        assert!(sink.ids().is_empty());
    }

    #[tokio::test]
    async fn http_oversize_rejected_before_sink() {
        let clock = Arc::new(MutableClock::new(NOW_MS));
        let limited = GraphWebhook::with_limits(SECRET.into(), registry(), 64, SKEW_MS).unwrap();
        let (app, sink) = app(limited, clock);
        let body = "x".repeat(65);
        let header = sign(SECRET, "1700000000", &body);
        let (status, body) = call(app, &[(SIGNATURE_HEADER, header)], &body).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert!(body.contains("GRAPH_WEBHOOK_TOO_LARGE"), "body={body}");
        assert!(sink.ids().is_empty());
    }

    #[tokio::test]
    async fn configured_router_delivers_only_bound_scope() {
        let clock = Arc::new(MutableClock::new(NOW_MS));
        let sink = Arc::new(FakeSink::new());
        let sink_port: Arc<dyn GraphWebhookSink> = sink.clone();
        let config = GraphWebhookConfig::new(
            GraphWebhookSecret::new(SECRET.into()).unwrap(),
            vec![subscription()],
        )
        .unwrap();
        let app = graph_webhook_configured_router(config, sink_port, clock).unwrap();
        let header = sign(SECRET, "1700000000", BODY);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, header)], BODY).await;
        assert_eq!(status, StatusCode::ACCEPTED, "body={body}");
        assert!(!body.contains(SECRET), "body={body}");
        let foreign = BODY
            .replace("company-1", "company-2")
            .replace("evt-1", "evt-2");
        let foreign_header = sign(SECRET, "1700000000", &foreign);
        let (status, body) = call(
            app,
            &[(SIGNATURE_HEADER, foreign_header)],
            &foreign,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "body={body}");
        assert!(body.contains("GRAPH_EVENT_SCOPE_MISMATCH"), "body={body}");
        assert!(!body.contains(SECRET), "body={body}");
        assert_eq!(sink.ids(), vec!["evt-1".to_owned()]);
    }

    #[tokio::test]
    async fn http_mutated_replay_rejected_without_enqueue() {
        let clock = Arc::new(MutableClock::new(NOW_MS));
        let mut issued = subscription();
        issued.id = "invoice-issued".into();
        issued.event_type = "finance.invoice.issued".into();
        issued.workflow = "issue".into();
        let mut foreign_company = subscription();
        foreign_company.id = "invoice-paid-company-2".into();
        foreign_company.company = CompanyId::new("company-2").unwrap();
        let mut foreign_product = subscription();
        foreign_product.id = "invoice-paid-crm".into();
        foreign_product.product = "crm".into();
        let registry =
            EventSubscriptions::new(vec![subscription(), issued, foreign_company, foreign_product])
                .unwrap();
        let webhook = GraphWebhook::new(SECRET.into(), registry).unwrap();
        let (app, sink) = app(webhook, clock);
        let header = sign(SECRET, "1700000000", BODY);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, header)], BODY).await;
        assert_eq!(status, StatusCode::ACCEPTED, "body={body}");
        assert_eq!(sink.ids(), vec!["evt-1".to_owned()]);
        for mutated in [
            r#"{"id":"evt-1","event_type":"finance.invoice.issued","company":"company-1","product":"finance"}"#,
            r#"{"id":"evt-1","event_type":"finance.invoice.paid","company":"company-2","product":"finance"}"#,
            r#"{"id":"evt-1","event_type":"finance.invoice.paid","company":"company-1","product":"crm"}"#,
        ] {
            let header = sign(SECRET, "1700000000", mutated);
            let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, header)], mutated).await;
            assert_eq!(status, StatusCode::CONFLICT, "body={body}");
            assert!(
                body.contains("GRAPH_WEBHOOK_EVENT_CONFLICT"),
                "body={body}"
            );
            assert_eq!(sink.ids(), vec!["evt-1".to_owned()]);
        }
        let header = sign(SECRET, "1700000000", BODY);
        let (status, body) = call(app, &[(SIGNATURE_HEADER, header)], BODY).await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert!(body.contains("\"delivery\":\"replayed\""), "body={body}");
        assert_eq!(
            sink.ids(),
            vec!["evt-1".to_owned(), "evt-1".to_owned()]
        );
    }

    #[tokio::test]
    async fn http_mutated_replay_to_unpublished_scope_rejected_without_enqueue() {
        let clock = Arc::new(MutableClock::new(NOW_MS));
        let (app, sink) = app(webhook(), clock);
        let header = sign(SECRET, "1700000000", BODY);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, header)], BODY).await;
        assert_eq!(status, StatusCode::ACCEPTED, "body={body}");
        assert_eq!(sink.ids(), vec!["evt-1".to_owned()]);
        let foreign = BODY.replace("company-1", "company-2");
        let header = sign(SECRET, "1700000000", &foreign);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, header)], &foreign).await;
        assert_eq!(status, StatusCode::CONFLICT, "body={body}");
        assert!(
            body.contains("GRAPH_WEBHOOK_EVENT_CONFLICT"),
            "body={body}"
        );
        assert_eq!(sink.ids(), vec!["evt-1".to_owned()]);
        let unknown = BODY.replace("finance.invoice.paid", "finance.invoice.issued");
        let header = sign(SECRET, "1700000000", &unknown);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, header)], &unknown).await;
        assert_eq!(status, StatusCode::CONFLICT, "body={body}");
        assert!(
            body.contains("GRAPH_WEBHOOK_EVENT_CONFLICT"),
            "body={body}"
        );
        assert_eq!(sink.ids(), vec!["evt-1".to_owned()]);
        let header = sign(SECRET, "1700000000", BODY);
        let (status, body) = call(app, &[(SIGNATURE_HEADER, header)], BODY).await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert!(body.contains("\"delivery\":\"replayed\""), "body={body}");
        assert_eq!(
            sink.ids(),
            vec!["evt-1".to_owned(), "evt-1".to_owned()]
        );
    }

    #[tokio::test]
    async fn http_mutated_replay_company_conflict_before_routing_oversize_first() {
        let clock = Arc::new(MutableClock::new(NOW_MS));
        let limited = GraphWebhook::with_limits(SECRET.into(), registry(), 128, SKEW_MS).unwrap();
        let (app, sink) = app(limited, clock);
        let header = sign(SECRET, "1700000000", BODY);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, header)], BODY).await;
        assert_eq!(status, StatusCode::ACCEPTED, "body={body}");
        assert_eq!(sink.ids(), vec!["evt-1".to_owned()]);
        let mutated = BODY.replace("company-1", "company-2");
        let header = sign(SECRET, "1700000000", &mutated);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, header)], &mutated).await;
        assert_eq!(status, StatusCode::CONFLICT, "body={body}");
        assert!(
            body.contains("GRAPH_WEBHOOK_EVENT_CONFLICT"),
            "body={body}"
        );
        assert_eq!(sink.ids(), vec!["evt-1".to_owned()]);
        let oversized = format!("{} ", "x".repeat(128));
        let header = sign(SECRET, "1700000000", &oversized);
        let (status, body) = call(app.clone(), &[(SIGNATURE_HEADER, header)], &oversized).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "body={body}");
        assert!(body.contains("GRAPH_WEBHOOK_TOO_LARGE"), "body={body}");
        assert_eq!(sink.ids(), vec!["evt-1".to_owned()]);
        let header = sign(SECRET, "1700000000", BODY);
        let (status, body) = call(app, &[(SIGNATURE_HEADER, header)], BODY).await;
        assert_eq!(status, StatusCode::OK, "body={body}");
        assert!(body.contains("\"delivery\":\"replayed\""), "body={body}");
        assert_eq!(
            sink.ids(),
            vec!["evt-1".to_owned(), "evt-1".to_owned()]
        );
    }

    fn owned_event(id: &str, product: &str) -> OwnerEvent {
        OwnerEvent {
            id: id.into(),
            event_type: "finance.invoice.paid".into(),
            company: CompanyId::new("company-1").unwrap(),
            product: product.into(),
        }
    }

    #[test]
    fn commit_rejects_mismatched_payload_without_overwriting_seen_entry() {
        let webhook = webhook();
        let event = owned_event("evt-commit-1", "finance");
        let mutated = owned_event("evt-commit-1", "crm");
        let claim = webhook.claim(&event).unwrap();
        webhook.commit(&mutated, claim);
        assert_eq!(
            code(webhook.claim(&mutated)),
            "GRAPH_WEBHOOK_EVENT_CONFLICT"
        );
        let duplicate = webhook.claim(&event).unwrap();
        assert!(!duplicate.owner);
        webhook.commit(&event, duplicate);
        assert_eq!(
            code(webhook.claim(&mutated)),
            "GRAPH_WEBHOOK_EVENT_CONFLICT"
        );
    }

    #[test]
    fn stale_commit_cannot_resurrect_forgotten_entry() {
        let webhook = webhook();
        let event = owned_event("evt-commit-2", "finance");
        let mutated = owned_event("evt-commit-2", "crm");
        let claim = webhook.claim(&event).unwrap();
        webhook.forget(&event, claim);
        webhook.commit(&event, claim);
        assert!(webhook.claim(&mutated).unwrap().owner);
    }

    #[test]
    fn concurrent_stale_forget_cannot_erase_successful_retry() {
        let webhook = webhook();
        let event = owned_event("evt-race-1", "finance");
        let mutated = owned_event("evt-race-1", "crm");
        let owner = webhook.claim(&event).unwrap();
        let duplicate = webhook.claim(&event).unwrap();
        assert!(owner.owner);
        assert!(!duplicate.owner);
        assert_eq!(owner.generation, duplicate.generation);
        webhook.commit(&event, duplicate);
        webhook.forget(&event, owner);
        assert_eq!(
            code(webhook.claim(&mutated)),
            "GRAPH_WEBHOOK_EVENT_CONFLICT"
        );

        let event = owned_event("evt-race-2", "finance");
        let mutated = owned_event("evt-race-2", "crm");
        let owner = webhook.claim(&event).unwrap();
        let duplicate = webhook.claim(&event).unwrap();
        webhook.forget(&event, owner);
        let retry = webhook.claim(&event).unwrap();
        assert!(retry.owner);
        assert_ne!(retry.generation, owner.generation);
        webhook.commit(&event, retry);
        webhook.forget(&event, duplicate);
        webhook.forget(&event, owner);
        assert_eq!(
            code(webhook.claim(&mutated)),
            "GRAPH_WEBHOOK_EVENT_CONFLICT"
        );
        assert!(webhook.claim(&event).is_ok());

        let event = owned_event("evt-race-3", "finance");
        let mutated = owned_event("evt-race-3", "crm");
        let owner = webhook.claim(&event).unwrap();
        let duplicate = webhook.claim(&event).unwrap();
        webhook.forget(&event, duplicate);
        assert_eq!(
            code(webhook.claim(&mutated)),
            "GRAPH_WEBHOOK_EVENT_CONFLICT"
        );
        webhook.forget(&event, owner);
        assert!(webhook.claim(&mutated).unwrap().owner);

        let event = owned_event("evt-race-4", "finance");
        let mutated = owned_event("evt-race-4", "crm");
        let owner = webhook.claim(&event).unwrap();
        let duplicate = webhook.claim(&event).unwrap();
        assert!(owner.owner);
        assert!(!duplicate.owner);
        assert_eq!(owner.generation, duplicate.generation);
        webhook.forget(&event, owner);
        let reclaim = webhook.claim(&mutated).unwrap();
        assert!(reclaim.owner);
        assert_ne!(reclaim.generation, duplicate.generation);
        webhook.commit(&event, duplicate);
        assert!(webhook.claim(&mutated).is_ok());
        assert_eq!(
            code(webhook.claim(&event)),
            "GRAPH_WEBHOOK_EVENT_CONFLICT"
        );
        webhook.commit(&mutated, reclaim);
        assert!(webhook.claim(&mutated).is_ok());
        assert_eq!(
            code(webhook.claim(&event)),
            "GRAPH_WEBHOOK_EVENT_CONFLICT"
        );
    }

    #[test]
    fn concurrent_claims_have_exactly_one_owner() {
        let webhook = Arc::new(webhook());
        let event = owned_event("evt-race-threads", "finance");
        let barrier = Arc::new(std::sync::Barrier::new(8));
        let mut handles = Vec::new();
        for _ in 0..8 {
            let webhook = Arc::clone(&webhook);
            let barrier = Arc::clone(&barrier);
            let event = event.clone();
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                webhook.claim(&event).unwrap()
            }));
        }
        let claims: Vec<Claim> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        assert_eq!(claims.iter().filter(|claim| claim.owner).count(), 1);
        assert!(claims
            .iter()
            .all(|claim| claim.generation == claims[0].generation));
        let mutated = owned_event("evt-race-threads", "crm");
        assert_eq!(
            code(webhook.claim(&mutated)),
            "GRAPH_WEBHOOK_EVENT_CONFLICT"
        );
    }
}
