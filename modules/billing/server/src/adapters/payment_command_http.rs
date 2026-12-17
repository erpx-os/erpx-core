//! Owner-local HTTP ingress for native `portal` / `setup` /
//! `resolve-legacy` / `payment-mode`.
//!
//! Transport facts only: registered Host/Holding target, exact
//! origin, Idempotency-Key, bounded exact JSON, and the platform
//! customer selector (`?holdingId=` on the `erpx` surface, exactly
//! as the native Billing workspace and forecast reads). Session/
//! authority/serializable Control unit and the Stripe ports are
//! composition backend responsibilities (nearest patterns:
//! `enrollment_command_http.rs`, `forecast_http.rs`).
use crate::domain::command::request_invalid;
use crate::domain::payment_command::{
    PaymentCommand, PaymentMode, Portal, ResolveLegacy, Setup, parse_result,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, HoldingId};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type BillingPaymentCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum BillingPaymentCommand {
    Portal(Portal),
    Setup(Setup),
    ResolveLegacy(ResolveLegacy),
    PaymentMode(PaymentMode),
}

impl BillingPaymentCommand {
    pub fn validate(&self) -> Result<(), BusinessError> {
        match self {
            Self::Portal(c) => {
                PaymentCommand::Portal(c.clone()).validate()?;
                Ok(())
            }
            Self::Setup(c) => {
                PaymentCommand::Setup(c.clone()).validate()?;
                Ok(())
            }
            Self::ResolveLegacy(c) => {
                PaymentCommand::ResolveLegacy(c.clone()).validate()?;
                Ok(())
            }
            Self::PaymentMode(c) => {
                PaymentCommand::PaymentMode(c.clone()).validate()?;
                Ok(())
            }
        }
    }
}

impl From<BillingPaymentCommand> for PaymentCommand {
    fn from(command: BillingPaymentCommand) -> Self {
        match command {
            BillingPaymentCommand::Portal(c) => Self::Portal(c),
            BillingPaymentCommand::Setup(c) => Self::Setup(c),
            BillingPaymentCommand::ResolveLegacy(c) => Self::ResolveLegacy(c),
            BillingPaymentCommand::PaymentMode(c) => Self::PaymentMode(c),
        }
    }
}

pub struct BillingPaymentCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: BillingPaymentCommand,
    pub headers: &'a HeaderMap,
    /// Platform selection of a customer Holding on the ERPX (`erpx`)
    /// surface; composition resolves it to the command target.
    pub platform_customer: Option<HoldingId>,
}

#[derive(Clone, Debug)]
pub struct BillingPaymentCommandHttpResponse {
    /// Exact `{ok:true}` or `{ok:true,url}` receipt payload.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

pub trait BillingPaymentCommandHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: BillingPaymentCommandHttpRequest<'a>,
    ) -> BillingPaymentCommandHttpFuture<'a, BillingPaymentCommandHttpResponse>;
}

pub struct BillingPaymentCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn BillingPaymentCommandHttpBackend>,
}

pub struct BillingPaymentCommandHttpState {
    targets: BTreeMap<(String, String), BillingPaymentCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingPaymentCommandHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_PAYMENT_SOURCE_INVALID",
        "The native Billing payment response is unavailable.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    }) || origin
        .strip_prefix("http://127.0.0.1:")
        .is_some_and(|port| {
            !port.is_empty() && port.chars().count() <= 5 && port.bytes().all(|byte| byte.is_ascii_digit())
        })
}

/// The platform command is addressed to the ERPX (`erpx`) Holding
/// surface with an explicit customer `holdingId`, mirroring the
/// native Billing workspace selection. Every other surface rejects
/// any query; the selector itself is one bounded exact value.
fn platform_customer(
    query: Option<&str>,
    holding_slug: &str,
) -> Result<Option<HoldingId>, BusinessError> {
    let Some(query) = query else {
        return Ok(None);
    };
    if holding_slug != "erpx" {
        return Err(request_invalid());
    }
    let id = query.strip_prefix("holdingId=").ok_or_else(request_invalid)?;
    if id.is_empty()
        || id.chars().count() > 64
        || !id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        })
    {
        return Err(request_invalid());
    }
    HoldingId::new(id).map(Some).map_err(|_| request_invalid())
}

fn secured(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    json_response(
        status,
        json!({"error": {"code": error.code, "message": error.message}}),
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LinkBody {
    version: i64,
    reason: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PaymentModeBody {
    version: i64,
    reason: String,
    payment_mode: Option<String>,
    consent: Option<bool>,
}

#[derive(Clone, Copy)]
enum Kind {
    Portal,
    Setup,
    ResolveLegacy,
    PaymentMode,
}

impl BillingPaymentCommandHttpState {
    pub fn new(targets: Vec<BillingPaymentCommandHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "BILLING_PAYMENT_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self { targets: configured })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?.ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        if unique_header(headers, "origin")?.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    pub async fn portal(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        self.dispatch(headers, holding_slug, query, body, Kind::Portal).await
    }

    pub async fn setup(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        self.dispatch(headers, holding_slug, query, body, Kind::Setup).await
    }

    pub async fn resolve_legacy(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        self.dispatch(headers, holding_slug, query, body, Kind::ResolveLegacy).await
    }

    pub async fn payment_mode(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        self.dispatch(headers, holding_slug, query, body, Kind::PaymentMode).await
    }

    async fn dispatch(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
        kind: Kind,
    ) -> Response {
        match self.dispatch_inner(headers, holding_slug, query, body, kind).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn dispatch_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
        kind: Kind,
    ) -> Result<Response, BusinessError> {
        let platform_customer = platform_customer(query, holding_slug)?;
        let target = self.target(headers, holding_slug)?;
        let content_type = unique_header(headers, "content-type")?
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(request_invalid());
        }
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(command_key_required)?;
        if !(8..=180).contains(&key.chars().count())
            || !key.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-')
            })
        {
            return Err(command_key_required());
        }
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let key = CommandKey::new(key)?;
        let command = match kind {
            Kind::Portal | Kind::Setup | Kind::ResolveLegacy => {
                let parsed =
                    serde_json::from_slice::<LinkBody>(body).map_err(|_| request_invalid())?;
                let fields = |key: CommandKey| (key, parsed.version, parsed.reason.clone());
                match kind {
                    Kind::Portal => {
                        let (key, version, reason) = fields(key);
                        BillingPaymentCommand::Portal(Portal {
                            key,
                            expected_version: version,
                            reason,
                        })
                    }
                    Kind::Setup => {
                        let (key, version, reason) = fields(key);
                        BillingPaymentCommand::Setup(Setup {
                            key,
                            expected_version: version,
                            reason,
                        })
                    }
                    _ => {
                        let (key, version, reason) = fields(key);
                        BillingPaymentCommand::ResolveLegacy(ResolveLegacy {
                            key,
                            expected_version: version,
                            reason,
                        })
                    }
                }
            }
            Kind::PaymentMode => {
                let parsed = serde_json::from_slice::<PaymentModeBody>(body)
                    .map_err(|_| request_invalid())?;
                BillingPaymentCommand::PaymentMode(PaymentMode {
                    key,
                    expected_version: parsed.version,
                    reason: parsed.reason,
                    payment_mode: parsed.payment_mode,
                    consent: parsed.consent,
                })
            }
        };
        command.validate()?;
        let response = target
            .target
            .backend
            .command(BillingPaymentCommandHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                command,
                headers,
                platform_customer,
            })
            .await?;
        let url = parse_result(&response.data.to_string()).map_err(|_| source_invalid())?;
        let data = match url {
            Some(url) => json!({"ok": true, "url": url}),
            None => json!({"ok": true}),
        };
        Ok(json_response(
            StatusCode::OK,
            json!({"data": data, "context": response.context}),
        ))
    }
}

async fn handle(
    state: Arc<BillingPaymentCommandHttpState>,
    holding_slug: String,
    request: Request,
    kind: Kind,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    match kind {
        Kind::Portal => state.portal(&headers, &holding_slug, query.as_deref(), &body).await,
        Kind::Setup => state.setup(&headers, &holding_slug, query.as_deref(), &body).await,
        Kind::ResolveLegacy => {
            state
                .resolve_legacy(&headers, &holding_slug, query.as_deref(), &body)
                .await
        }
        Kind::PaymentMode => {
            state
                .payment_mode(&headers, &holding_slug, query.as_deref(), &body)
                .await
        }
    }
}

async fn portal_handler(
    State(state): State<Arc<BillingPaymentCommandHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    handle(state, holding_slug, request, Kind::Portal).await
}

async fn setup_handler(
    State(state): State<Arc<BillingPaymentCommandHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    handle(state, holding_slug, request, Kind::Setup).await
}

async fn resolve_legacy_handler(
    State(state): State<Arc<BillingPaymentCommandHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    handle(state, holding_slug, request, Kind::ResolveLegacy).await
}

async fn payment_mode_handler(
    State(state): State<Arc<BillingPaymentCommandHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    handle(state, holding_slug, request, Kind::PaymentMode).await
}

pub fn billing_payment_command_router(
    targets: Vec<BillingPaymentCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingPaymentCommandHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/stripe/portal",
            post(portal_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/stripe/setup",
            post(setup_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/stripe/resolve-legacy",
            post(resolve_legacy_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/payment-mode",
            post(payment_mode_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        data: Value,
        error: Option<BusinessError>,
    }

    impl Fake {
        fn ok(data: Value) -> Self {
            Self { seen: Mutex::new(Vec::new()), data, error: None }
        }
    }

    impl BillingPaymentCommandHttpBackend for Fake {
        fn command<'a>(
            &'a self,
            request: BillingPaymentCommandHttpRequest<'a>,
        ) -> BillingPaymentCommandHttpFuture<'a, BillingPaymentCommandHttpResponse> {
            Box::pin(async move {
                let customer = request
                    .platform_customer
                    .as_ref()
                    .map(|holding| format!("|{}", holding.as_str()))
                    .unwrap_or_default();
                let (action, detail) = match &request.command {
                    BillingPaymentCommand::Portal(_) => ("portal", String::new()),
                    BillingPaymentCommand::Setup(_) => ("setup", String::new()),
                    BillingPaymentCommand::ResolveLegacy(_) => {
                        ("resolve-legacy", String::new())
                    }
                    BillingPaymentCommand::PaymentMode(c) => (
                        "payment-mode",
                        c.payment_mode.clone().unwrap_or_default(),
                    ),
                };
                self.seen.lock().unwrap().push(format!(
                    "{action}|{}|{}{customer}|{detail}",
                    request.host, request.holding_slug
                ));
                if let Some(error) = self.error.clone() {
                    return Err(error);
                }
                Ok(BillingPaymentCommandHttpResponse {
                    data: self.data.clone(),
                    context: json!({"userId": "admin"}),
                })
            })
        }
    }

    const HOST: &str = "acme.example.test";
    const ORIGIN: &str = "https://acme.example.test";
    const KEY: &str = "billing-payment-0001";
    const LINK_BODY: &[u8] = br#"{"version":2,"reason":"Open the billing portal"}"#;
    const MODE_BODY: &[u8] =
        br#"{"version":2,"reason":"Switch to manual payment","paymentMode":"manual"}"#;
    const NOT_FOUND_BODY: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const ORIGIN_BODY: &str =
        r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;
    const KEY_BODY: &str =
        r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}"#;
    const INVALID_BODY: &str =
        r#"{"error":{"code":"BILLING_REQUEST_INVALID","message":"Use one bounded Billing request."}}"#;
    const SOURCE_BODY: &str = r#"{"error":{"code":"BILLING_PAYMENT_SOURCE_INVALID","message":"The native Billing payment response is unavailable."}}"#;

    fn target(backend: Arc<Fake>) -> BillingPaymentCommandHttpTarget {
        BillingPaymentCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend,
        }
    }

    fn state() -> (BillingPaymentCommandHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake::ok(json!({"ok": true})));
        (
            BillingPaymentCommandHttpState::new(vec![target(fake.clone())]).unwrap(),
            fake,
        )
    }

    fn headers(overrides: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static(HOST));
        headers.insert("content-type", HeaderValue::from_static("application/json"));
        headers.insert("idempotency-key", HeaderValue::from_static(KEY));
        headers.insert("origin", HeaderValue::from_static(ORIGIN));
        for (name, value) in overrides {
            if value.is_empty() {
                headers.remove(*name);
            } else {
                headers.insert(*name, value.parse().unwrap());
            }
        }
        headers
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn body_of(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = block_on(to_bytes(response.into_body(), 64 * 1024)).unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn assert_error(response: Response, status: StatusCode, expected: &str) {
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        let (actual, body) = body_of(response);
        assert_eq!(actual, status);
        assert_eq!(body, expected);
    }

    #[test]
    fn portal_returns_the_validated_link_envelope() {
        let fake = Arc::new(Fake::ok(
            json!({"ok": true, "url": "https://billing.stripe.com/p/session/test_1"}),
        ));
        let state = BillingPaymentCommandHttpState::new(vec![target(fake.clone())]).unwrap();
        let response = block_on(state.portal(&headers(&[]), "acme", None, LINK_BODY));
        assert_eq!(response.headers()["content-type"], "application/json");
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"context":{"userId":"admin"},"data":{"ok":true,"url":"https://billing.stripe.com/p/session/test_1"}}"#
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["portal|acme.example.test|acme|"]
        );
    }

    #[test]
    fn setup_resolve_legacy_and_payment_mode_dispatch() {
        let (state, fake) = state();
        let (status, body) = body_of(block_on(
            state.setup(&headers(&[]), "acme", None, LINK_BODY),
        ));
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, r#"{"context":{"userId":"admin"},"data":{"ok":true}}"#);
        let (status, _) = body_of(block_on(
            state.resolve_legacy(&headers(&[]), "acme", None, LINK_BODY),
        ));
        assert_eq!(status, StatusCode::OK);
        let (status, body) = body_of(block_on(
            state.payment_mode(&headers(&[]), "acme", None, MODE_BODY),
        ));
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, r#"{"context":{"userId":"admin"},"data":{"ok":true}}"#);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "setup|acme.example.test|acme|",
                "resolve-legacy|acme.example.test|acme|",
                "payment-mode|acme.example.test|acme|manual",
            ]
        );
    }

    #[test]
    fn platform_selector_is_exact() {
        let fake = Arc::new(Fake::ok(json!({"ok": true})));
        let state = BillingPaymentCommandHttpState::new(vec![
            target(fake.clone()),
            BillingPaymentCommandHttpTarget {
                host: "admin.example.test".into(),
                holding_slug: "erpx".into(),
                origin: "https://admin.example.test".into(),
                backend: fake.clone(),
            },
        ])
        .unwrap();
        let admin = headers(&[
            ("host", "admin.example.test"),
            ("origin", "https://admin.example.test"),
        ]);
        let (status, _) = body_of(block_on(
            state.portal(&admin, "erpx", Some("holdingId=h001"), LINK_BODY),
        ));
        assert_eq!(status, StatusCode::OK);
        for query in ["holdingId=", "holdingId=h001&other=1", "holdingId=H001"] {
            assert_error(
                block_on(state.portal(&admin, "erpx", Some(query), LINK_BODY)),
                StatusCode::UNPROCESSABLE_ENTITY,
                INVALID_BODY,
            );
        }
        assert_error(
            block_on(state.portal(&headers(&[]), "acme", Some("holdingId=h001"), LINK_BODY)),
            StatusCode::UNPROCESSABLE_ENTITY,
            INVALID_BODY,
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["portal|admin.example.test|erpx|h001|"]
        );
    }

    #[test]
    fn transport_edges_reject_exactly() {
        let (state, fake) = state();
        assert_error(
            block_on(state.portal(
                &headers(&[("host", "evil.example.test")]),
                "acme",
                None,
                LINK_BODY,
            )),
            StatusCode::NOT_FOUND,
            NOT_FOUND_BODY,
        );
        assert_error(
            block_on(state.portal(
                &headers(&[("origin", "https://evil.example.test")]),
                "acme",
                None,
                LINK_BODY,
            )),
            StatusCode::FORBIDDEN,
            ORIGIN_BODY,
        );
        for value in ["", "short12", "billing access 1"] {
            assert_error(
                block_on(state.portal(
                    &headers(&[("idempotency-key", value)]),
                    "acme",
                    None,
                    LINK_BODY,
                )),
                StatusCode::UNPROCESSABLE_ENTITY,
                KEY_BODY,
            );
        }
        assert_error(
            block_on(state.portal(
                &headers(&[("content-type", "text/plain")]),
                "acme",
                None,
                LINK_BODY,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            INVALID_BODY,
        );
        assert_error(
            block_on(state.portal(
                &headers(&[]),
                "acme",
                None,
                br#"{"version":2,"reason":"Open the billing portal","extra":1}"#,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            INVALID_BODY,
        );
        assert_error(
            block_on(state.portal(
                &headers(&[]),
                "acme",
                None,
                br#"{"version":2,"reason":"no"}"#,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            INVALID_BODY,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn bad_backend_data_and_backend_errors_are_exact() {
        let fake = Arc::new(Fake::ok(json!({"ok": true, "extra": 1})));
        let state = BillingPaymentCommandHttpState::new(vec![target(fake)]).unwrap();
        assert_error(
            block_on(state.portal(&headers(&[]), "acme", None, LINK_BODY)),
            StatusCode::SERVICE_UNAVAILABLE,
            SOURCE_BODY,
        );

        let fake = Arc::new(Fake::ok(
            json!({"ok": true, "url": "https://evil.example.test/x"}),
        ));
        let state = BillingPaymentCommandHttpState::new(vec![target(fake)]).unwrap();
        assert_error(
            block_on(state.portal(&headers(&[]), "acme", None, LINK_BODY)),
            StatusCode::SERVICE_UNAVAILABLE,
            SOURCE_BODY,
        );

        let mut conflict = Fake::ok(json!({"ok": true}));
        conflict.error = Some(BusinessError::new(
            FailureKind::Conflict,
            "VERSION_CONFLICT",
            "Billing changed. Refresh and review again.",
        ));
        let state = BillingPaymentCommandHttpState::new(vec![target(Arc::new(conflict))]).unwrap();
        assert_error(
            block_on(state.portal(&headers(&[]), "acme", None, LINK_BODY)),
            StatusCode::CONFLICT,
            r#"{"error":{"code":"VERSION_CONFLICT","message":"Billing changed. Refresh and review again."}}"#,
        );
    }
}
