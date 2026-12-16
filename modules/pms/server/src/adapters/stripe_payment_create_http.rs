//! Native PMS counter-Stripe payment creation HTTP ingress for
//! `POST /api/v1/holdings/{holdingSlug}/pms/stripe-payments`.
//!
//! Mirrors the retained TS route exactly: browser-origin gate, bounded
//! JSON body parsed by the shared `parse_create_stripe_payment_command`
//! (missing/empty `Idempotency-Key` is the retained 422
//! `IDEMPOTENCY_KEY_REQUIRED`), then the composition backend resolves the
//! Account session/actor and purchased unit and invokes the owner
//! `create_pms_stripe_payment` facade over the sqlx adapter and the
//! verified Stripe provider port. The handler executes no SQL and makes
//! no provider call itself.
use crate::adapters::pms_http::{
    PmsCreateStripePaymentCommand, parse_create_stripe_payment_command,
};
use crate::application::stripe_payment::CounterCreateResult;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const IDEMPOTENCY_KEY: HeaderName = HeaderName::from_static("idempotency-key");

pub type PmsStripePaymentCreateHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct PmsStripePaymentCreateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: PmsCreateStripePaymentCommand,
}

/// Composition-owned Account session, actor, purchased unit and verified
/// provider binding. The router never mints a session, actor, Company,
/// permission or provider result.
pub trait PmsStripePaymentCreateHttpBackend: Send + Sync {
    fn create<'a>(
        &'a self,
        request: PmsStripePaymentCreateRequest<'a>,
    ) -> PmsStripePaymentCreateHttpFuture<'a, CounterCreateResult>;
}

/// Fail-closed backend until composition binds the verified Stripe
/// transport (POS `StripeApiClient` over the counter transport port),
/// the PostgreSQL counter repository and the purchase guard. Creation
/// is never faked: every well-formed request receives the same 503 the
/// `pms_http` trait default returns, so a mount without a real provider
/// can never mint a QR or a success payload.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailablePmsStripePaymentCreateBackend;

impl PmsStripePaymentCreateHttpBackend for UnavailablePmsStripePaymentCreateBackend {
    fn create<'a>(
        &'a self,
        _request: PmsStripePaymentCreateRequest<'a>,
    ) -> PmsStripePaymentCreateHttpFuture<'a, CounterCreateResult> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PMS_STRIPE_PAYMENT_UNAVAILABLE",
                "The native Stripe payment creation is unavailable.",
            ))
        })
    }
}

/// Exact registered Holding target for the mounted owner router.
pub struct PmsStripePaymentCreateHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn PmsStripePaymentCreateHttpBackend>,
}

struct PmsStripePaymentCreateState {
    targets: BTreeMap<(String, String), PmsStripePaymentCreateHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "PMS_STRIPE_PAYMENT_REQUEST_INVALID",
        "Use one bounded Stripe payment request.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn configured_targets(
    targets: Vec<PmsStripePaymentCreateHttpTarget>,
) -> Result<BTreeMap<(String, String), PmsStripePaymentCreateHttpTarget>, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || target.origin.is_empty()
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "PMS_STRIPE_PAYMENT_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "PMS_STRIPE_PAYMENT_CONFIG_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(configured)
}

/// Mount entry point with exact registered Holding targets and their backends.
pub fn pms_stripe_payment_create_router(
    targets: Vec<PmsStripePaymentCreateHttpTarget>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pms/stripe-payments",
            post(create_payment),
        )
        .with_state(Arc::new(PmsStripePaymentCreateState {
            targets: configured_targets(targets)?,
        })))
}

async fn create_payment(
    State(state): State<Arc<PmsStripePaymentCreateState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let target = state
            .targets
            .get(&(host, slug.clone()))
            .ok_or_else(missing)?;
        if unique_header(request.headers(), header::ORIGIN)? != Some(target.origin.as_str()) {
            return Err(origin_forbidden());
        }
        if !unique_header(request.headers(), header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(malformed());
        }
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let headers = request.headers().clone();
        let idempotency_key = unique_header(&headers, IDEMPOTENCY_KEY)?.map(str::to_owned);
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let command = parse_create_stripe_payment_command(&bytes, idempotency_key.as_deref())?;
        let view = target
            .backend
            .create(PmsStripePaymentCreateRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command,
            })
            .await?;
        Ok::<_, BusinessError>(serde_json::json!({"data": view}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<PmsCreateStripePaymentCommand>>,
    }

    impl PmsStripePaymentCreateHttpBackend for Fake {
        fn create<'a>(
            &'a self,
            request: PmsStripePaymentCreateRequest<'a>,
        ) -> PmsStripePaymentCreateHttpFuture<'a, CounterCreateResult> {
            self.seen.lock().unwrap().push(request.command.clone());
            let command = request.command;
            Box::pin(async move {
                Ok(CounterCreateResult {
                    id: command.idempotency_key,
                    state: "pending".into(),
                    kind: command.kind,
                    amount_minor: command.amount_minor,
                    qr_data: Some("qr".into()),
                    expires_at: 42,
                    entry_id: None,
                    refund_state: None,
                    payer_email_provided: !command.payer_email.is_empty(),
                })
            })
        }
    }

    fn target() -> PmsStripePaymentCreateHttpTarget {
        PmsStripePaymentCreateHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Fake {
                seen: Mutex::new(Vec::new()),
            }),
        }
    }

    fn state() -> Arc<PmsStripePaymentCreateState> {
        Arc::new(PmsStripePaymentCreateState {
            targets: configured_targets(vec![target()]).unwrap(),
        })
    }

    const KEY: &str = "11111111-2222-3333-4444-555555555555";
    const BODY: &str = r#"{"propertyId":"prop","guestAccountId":"guest","kind":"receipt","amountMinor":2500,"payerEmail":"g@x.test"}"#;

    async fn call(
        host: &str,
        origin: Option<&str>,
        key: Option<&str>,
        body: &'static str,
    ) -> Response {
        let mut builder = Request::builder()
            .method("POST")
            .header(header::HOST, host)
            .header(header::CONTENT_TYPE, "application/json")
            .uri("/api/v1/holdings/acme/pms/stripe-payments");
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        if let Some(key) = key {
            builder = builder.header(IDEMPOTENCY_KEY, key);
        }
        create_payment(
            State(state()),
            Path("acme".to_owned()),
            builder.body(Body::from(body)).unwrap(),
        )
        .await
    }

    async fn error_code(response: Response) -> String {
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        value["error"]["code"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    #[test]
    fn rejects_invalid_target_configuration() {
        assert_eq!(
            pms_stripe_payment_create_router(vec![]).unwrap_err().code,
            "PMS_STRIPE_PAYMENT_CONFIG_INVALID"
        );
        assert!(pms_stripe_payment_create_router(vec![target()]).is_ok());
    }

    #[tokio::test]
    async fn foreign_host_bad_origin_and_missing_key_fail_closed() {
        let response = call(
            "attacker.example.test",
            Some("https://acme.jesadakorn.com"),
            Some(KEY),
            BODY,
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let response = call(
            "acme.jesadakorn.com",
            Some("https://attacker.example.test"),
            Some(KEY),
            BODY,
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(error_code(response).await, "ORIGIN_FORBIDDEN");
        let response = call(
            "acme.jesadakorn.com",
            Some("https://acme.jesadakorn.com"),
            None,
            BODY,
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(error_code(response).await, "IDEMPOTENCY_KEY_REQUIRED");
        let response = call(
            "acme.jesadakorn.com",
            Some("https://acme.jesadakorn.com"),
            Some(KEY),
            "{}",
        )
        .await;
        assert_eq!(
            error_code(response).await,
            "PMS_STRIPE_PAYMENT_REQUEST_INVALID"
        );
    }

    #[tokio::test]
    async fn complete_payload_envelope() {
        let response = call(
            "acme.jesadakorn.com",
            Some("https://acme.jesadakorn.com"),
            Some(KEY),
            BODY,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["data"]["id"], KEY);
        assert_eq!(value["data"]["state"], "pending");
        assert_eq!(value["data"]["amountMinor"], 2500);
        assert_eq!(value["data"]["qrData"], "qr");
        assert_eq!(value["data"]["payerEmailProvided"], true);
        assert!(value["data"].get("amount_minor").is_none());
    }

    async fn call_unavailable() -> Response {
        let state = Arc::new(PmsStripePaymentCreateState {
            targets: configured_targets(vec![PmsStripePaymentCreateHttpTarget {
                host: "acme.jesadakorn.com".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.jesadakorn.com".into(),
                backend: Arc::new(UnavailablePmsStripePaymentCreateBackend),
            }])
            .unwrap(),
        });
        let request = Request::builder()
            .method("POST")
            .header(header::HOST, "acme.jesadakorn.com")
            .header(header::ORIGIN, "https://acme.jesadakorn.com")
            .header(header::CONTENT_TYPE, "application/json")
            .header(IDEMPOTENCY_KEY, KEY)
            .uri("/api/v1/holdings/acme/pms/stripe-payments")
            .body(Body::from(BODY))
            .unwrap();
        create_payment(State(state), Path("acme".to_owned()), request).await
    }

    #[tokio::test]
    async fn unavailable_backend_fails_closed_without_faking_success() {
        let response = call_unavailable().await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["error"]["code"], "PMS_STRIPE_PAYMENT_UNAVAILABLE");
        assert!(value.get("data").is_none());
    }
}
