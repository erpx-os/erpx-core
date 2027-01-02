//! Owner-local HTTP ingress for the native Ecommerce catalog, channel draft
//! and channel/listing review commands.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! Idempotency-Key, bounded exact JSON input and business-error mapping. The
//! normal Account session, current Company/branch authority, package admission
//! and serializable owner unit remain composition responsibilities supplied
//! through the backend trait.
use crate::channel::domain::channel::CreateChannel;
use crate::shared::domain::command::request_invalid;
use crate::review::domain::review::{ReviewAction, ReviewCommand, ReviewKind};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, get, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;
const CATALOG_LIMIT: usize = 500;

pub type EcommerceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct EcommerceCatalogHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct EcommerceChannelHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub name: &'a str,
    pub channel_type: &'a str,
    pub configuration: &'a Value,
    pub headers: &'a HeaderMap,
}

pub struct EcommerceReviewHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub kind: ReviewKind,
    pub id: &'a str,
    pub action: ReviewAction,
    pub expected_version: i64,
    pub reason: &'a str,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct EcommerceHttpResponse {
    /// Owner catalog page or exact `{id,status,version}` command receipt.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

impl EcommerceHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({ "data": self.data, "context": self.context })
    }
}

/// Composition-owned Account session, authority and owner-unit adapter.
/// The router never mints a session, actor, Company scope, package purchase or
/// grant.
pub trait EcommerceHttpBackend: Send + Sync {
    fn catalog<'a>(
        &'a self,
        request: EcommerceCatalogHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse>;

    fn create_channel<'a>(
        &'a self,
        request: EcommerceChannelHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse>;

    fn review<'a>(
        &'a self,
        request: EcommerceReviewHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse>;

    fn authenticate<'a>(
        &'a self,
        request: EcommerceCatalogHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, ()> {
        Box::pin(async move { self.catalog(request).await.map(|_| ()) })
    }
}

pub struct EcommerceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub company_id: String,
    pub backend: Arc<dyn EcommerceHttpBackend>,
}

pub struct EcommerceHttpState {
    targets: BTreeMap<(String, String, String), EcommerceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a EcommerceHttpTarget,
    host: &'a str,
    selection: Result<(), BusinessError>,
}

impl ParsedTarget<'_> {
    async fn require_selection(&self, headers: &HeaderMap) -> Result<(), BusinessError> {
        let Err(selection) = &self.selection else {
            return Ok(());
        };
        let selection = selection.clone();
        self.target
            .backend
            .authenticate(EcommerceCatalogHttpRequest {
                host: self.host,
                holding_slug: &self.target.holding_slug,
                headers,
            })
            .await?;
        Err(selection)
    }
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

fn company_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_COMPANY_REQUIRED",
        "Select the Company before reading this Holding workspace.",
    )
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

pub(crate) fn unique_header<'a>(
    headers: &'a HeaderMap,
    name: &str,
) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

pub(crate) fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

impl EcommerceHttpState {
    pub fn new(targets: Vec<EcommerceHttpTarget>) -> Result<Self, BusinessError> {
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
                || target.company_id.is_empty()
                || configured
                    .insert(
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.company_id.clone(),
                        ),
                        target,
                    )
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "ECOMMERCE_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let requested = unique_header(headers, "x-erpx-context-company")?;
        let mut candidates = self
            .targets
            .iter()
            .filter(|((h, slug, _), _)| h == host && slug == holding_slug);
        let Some((_, first)) = candidates.next() else {
            return Err(missing());
        };
        let (target, selection) = match requested {
            Some(company) => match self.targets.get(&(
                host.to_owned(),
                holding_slug.to_owned(),
                company.to_owned(),
            )) {
                Some(target) => (target, Ok(())),
                None => (first, Err(context_changed())),
            },
            None => {
                if candidates.next().is_some() {
                    (first, Err(company_required()))
                } else {
                    (first, Ok(()))
                }
            }
        };
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget {
            target,
            host,
            selection,
        })
    }

    fn content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
        let content_type = unique_header(headers, "content-type")?
            .ok_or_else(request_invalid)?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(request_invalid());
        }
        Ok(())
    }

    fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(command_key_required)?;
        CommandKey::new(key)
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn catalog(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self.catalog_inner(headers, holding_slug, query).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn catalog_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        target.require_selection(headers).await?;
        let response = target
            .target
            .backend
            .catalog(EcommerceCatalogHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
            })
            .await?;
        if !valid_catalog(&response.data) || !response.context.is_object() {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "ECOMMERCE_SOURCE_INVALID",
                "The Ecommerce catalog could not be read back.",
            ));
        }
        Ok(response.value())
    }

    /// Exact POST handler for a channel draft used by the Router and tests.
    pub async fn create_channel(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .create_channel_inner(headers, holding_slug, query, body)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn create_channel_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let (name, channel_type, configuration) = parse_channel(body)?;
        target.require_selection(headers).await?;
        let response = target
            .target
            .backend
            .create_channel(EcommerceChannelHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                key: key.as_str(),
                name: &name,
                channel_type: &channel_type,
                configuration: &configuration,
                headers,
            })
            .await?;
        if !valid_command(&response.data) || !response.context.is_object() {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "ECOMMERCE_SOURCE_INVALID",
                "The Ecommerce channel receipt could not be read back.",
            ));
        }
        Ok(response.value())
    }

    /// Exact POST handler for a channel/listing review used by tests.
    pub async fn review(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self.review_inner(headers, holding_slug, query, body).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn review_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let review = parse_review(body, key)?;
        target.require_selection(headers).await?;
        let response = target
            .target
            .backend
            .review(EcommerceReviewHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                key: review.key.as_str(),
                kind: review.kind,
                id: review.id.as_str(),
                action: review.action,
                expected_version: review.expected_version,
                reason: &review.reason,
                headers,
            })
            .await?;
        if !valid_command(&response.data) || !response.context.is_object() {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "ECOMMERCE_SOURCE_INVALID",
                "The Ecommerce review receipt could not be read back.",
            ));
        }
        Ok(response.value())
    }
}

fn valid_catalog(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        if object.len() != 2 || !object.contains_key("channels") || !object.contains_key("listings")
        {
            return false;
        }
        object
            .get("channels")
            .and_then(Value::as_array)
            .is_some_and(|rows| rows.len() <= CATALOG_LIMIT && rows.iter().all(Value::is_object))
            && object
                .get("listings")
                .and_then(Value::as_array)
                .is_some_and(|rows| {
                    rows.len() <= CATALOG_LIMIT && rows.iter().all(Value::is_object)
                })
    })
}

pub(crate) fn valid_command(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == 3
            && object
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty() && id.chars().count() <= 200)
            && object
                .get("status")
                .and_then(Value::as_str)
                .is_some_and(|status| !status.is_empty() && status.chars().count() <= 40)
            && object
                .get("version")
                .and_then(Value::as_i64)
                .is_some_and(|version| version >= 1)
    })
}

pub(crate) fn parse_channel(body: &[u8]) -> Result<(String, String, Value), BusinessError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| request_invalid())?;
    let Some(object) = value.as_object() else {
        return Err(request_invalid());
    };
    if object.len() != 3
        || !object.contains_key("name")
        || !object.contains_key("channelType")
        || !object.contains_key("configuration")
    {
        return Err(request_invalid());
    }
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(request_invalid)?;
    let channel_type = object
        .get("channelType")
        .and_then(Value::as_str)
        .ok_or_else(request_invalid)?;
    let configuration = object
        .get("configuration")
        .filter(|value| value.is_object())
        .cloned()
        .ok_or_else(request_invalid)?;
    let key = CommandKey::new("ecommerce-http-parse")?;
    let command = CreateChannel {
        key,
        name: name.to_owned(),
        channel_type: channel_type.to_owned(),
        configuration,
    };
    let validated = command.validate()?;
    Ok((
        validated.name,
        validated.channel_type,
        command.configuration,
    ))
}

pub(crate) fn parse_review(body: &[u8], key: CommandKey) -> Result<ReviewCommand, BusinessError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| request_invalid())?;
    let Some(object) = value.as_object() else {
        return Err(request_invalid());
    };
    if object.len() != 5
        || !object.contains_key("kind")
        || !object.contains_key("id")
        || !object.contains_key("action")
        || !object.contains_key("expectedVersion")
        || !object.contains_key("reason")
    {
        return Err(request_invalid());
    }
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .and_then(ReviewKind::parse)
        .ok_or_else(request_invalid)?;
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(request_invalid)?;
    let action = object
        .get("action")
        .and_then(Value::as_str)
        .and_then(ReviewAction::parse)
        .ok_or_else(request_invalid)?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .ok_or_else(request_invalid)?;
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(request_invalid)?;
    let command = ReviewCommand {
        key,
        kind,
        id: RecordId::new(id).map_err(|_| request_invalid())?,
        action,
        expected_version,
        reason: reason.to_owned(),
    };
    command.validate()?;
    Ok(command)
}

fn status_code(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

pub(crate) fn error_response(error: BusinessError) -> Response {
    (
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

pub(crate) fn bounded(value: Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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

pub fn ecommerce_router(targets: Vec<EcommerceHttpTarget>) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/ecommerce/catalog",
            get(catalog_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/ecommerce/channels",
            post(create_channel_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/ecommerce/reviews",
            post(review_handler),
        )
        .with_state(Arc::new(EcommerceHttpState::new(targets)?)))
}

async fn catalog_handler(
    State(state): State<Arc<EcommerceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .catalog(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn create_channel_handler(
    State(state): State<Arc<EcommerceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .create_channel(&parts.headers, &slug, parts.uri.query(), &body)
        .await
}

async fn review_handler(
    State(state): State<Arc<EcommerceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .review(&parts.headers, &slug, parts.uri.query(), &body)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Probe;

    impl EcommerceHttpBackend for Probe {
        fn catalog<'a>(
            &'a self,
            _request: EcommerceCatalogHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            Box::pin(async { Err(missing()) })
        }

        fn create_channel<'a>(
            &'a self,
            _request: EcommerceChannelHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            Box::pin(async { Err(missing()) })
        }

        fn review<'a>(
            &'a self,
            _request: EcommerceReviewHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    struct Gate {
        unauthenticated: bool,
        calls: Arc<std::sync::Mutex<Vec<&'static str>>>,
    }

    impl Gate {
        fn receipt() -> EcommerceHttpResponse {
            EcommerceHttpResponse {
                data: serde_json::json!({"id":"channel-1","status":"draft","version":1}),
                context: serde_json::json!({}),
            }
        }
    }

    impl EcommerceHttpBackend for Gate {
        fn catalog<'a>(
            &'a self,
            _request: EcommerceCatalogHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("catalog");
                if self.unauthenticated {
                    return Err(BusinessError::new(
                        FailureKind::Unauthenticated,
                        "UNAUTHENTICATED",
                        "Sign in before continuing.",
                    ));
                }
                Ok(EcommerceHttpResponse {
                    data: serde_json::json!({"channels":[],"listings":[]}),
                    context: serde_json::json!({}),
                })
            })
        }

        fn create_channel<'a>(
            &'a self,
            _request: EcommerceChannelHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("create");
                Ok(Self::receipt())
            })
        }

        fn review<'a>(
            &'a self,
            _request: EcommerceReviewHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            Box::pin(async move {
                self.calls.lock().unwrap().push("review");
                Ok(Self::receipt())
            })
        }
    }

    fn gate_state(
        unauthenticated: bool,
    ) -> (EcommerceHttpState, Arc<std::sync::Mutex<Vec<&'static str>>>) {
        let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
        let backend: Arc<dyn EcommerceHttpBackend> = Arc::new(Gate {
            unauthenticated,
            calls: calls.clone(),
        });
        (
            shop_state_with(&["company-1", "company-2"], backend),
            calls,
        )
    }

    fn shop_target(company_id: &str) -> EcommerceHttpTarget {
        shop_target_with(company_id, Arc::new(Probe))
    }

    fn shop_target_with(
        company_id: &str,
        backend: Arc<dyn EcommerceHttpBackend>,
    ) -> EcommerceHttpTarget {
        EcommerceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: company_id.into(),
            backend,
        }
    }

    fn shop_state(companies: &[&str]) -> EcommerceHttpState {
        EcommerceHttpState::new(companies.iter().map(|c| shop_target(c)).collect()).unwrap()
    }

    fn shop_state_with(
        companies: &[&str],
        backend: Arc<dyn EcommerceHttpBackend>,
    ) -> EcommerceHttpState {
        EcommerceHttpState::new(
            companies
                .iter()
                .map(|c| shop_target_with(c, backend.clone()))
                .collect(),
        )
        .unwrap()
    }

    fn shop_headers(company: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("acme.example.test"));
        if let Some(company) = company {
            headers.insert(
                header::HeaderName::from_static("x-erpx-context-company"),
                HeaderValue::from_str(company).unwrap(),
            );
        }
        headers
    }

    fn shop_err(result: Result<ParsedTarget<'_>, BusinessError>) -> BusinessError {
        match result {
            Err(error) => error,
            Ok(_) => panic!("expected target selection error"),
        }
    }

    #[test]
    fn origin_port_bound_counts_unicode_scalars() {
        assert!(valid_origin("https://acme.example.test"));
        assert!(valid_origin("https://acme.example.test:443"));
        assert!(valid_origin("https://acme.example.test:12345"));
        assert!(!valid_origin("https://acme.example.test:123456"));
        assert!(!valid_origin("https://acme.example.test:0"));
        assert!(!valid_origin(&format!(
            "https://acme.example.test:{}",
            "é".repeat(5)
        )));
        assert!(!valid_origin(&format!(
            "https://acme.example.test:{}",
            "😀".repeat(3)
        )));
    }

    #[test]
    fn configuration_keys_by_exact_host_holding_company_triple() {
        assert!(EcommerceHttpState::new(vec![shop_target("company-1")]).is_ok());
        assert!(
            EcommerceHttpState::new(vec![shop_target("company-1"), shop_target("company-2")])
                .is_ok()
        );
        assert!(
            EcommerceHttpState::new(vec![shop_target("company-1"), shop_target("company-1")])
                .is_err()
        );
        assert!(EcommerceHttpState::new(vec![shop_target("")]).is_err());
    }

    #[test]
    fn selection_picks_exact_company_and_preserves_single_target() {
        let multi = shop_state(&["company-1", "company-2"]);
        let exact_headers = shop_headers(Some("company-2"));
        let exact = multi.target(&exact_headers, "acme").unwrap();
        assert_eq!(exact.target.company_id, "company-2");
        assert!(exact.selection.is_ok());
        let single = shop_state(&["company-1"]);
        let only_headers = shop_headers(None);
        let only = single.target(&only_headers, "acme").unwrap();
        assert_eq!(only.target.company_id, "company-1");
        assert!(only.selection.is_ok());
    }

    #[test]
    fn selection_defers_mismatch_or_ambiguity_to_fallback_target() {
        let multi = shop_state(&["company-1", "company-2"]);
        let ambiguous_headers = shop_headers(None);
        let ambiguous = multi.target(&ambiguous_headers, "acme").unwrap();
        assert_eq!(ambiguous.target.company_id, "company-1");
        let missing_company = ambiguous.selection.unwrap_err();
        assert_eq!(missing_company.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(missing_company.kind, FailureKind::Conflict);
        let forged_headers = shop_headers(Some("company-unknown"));
        let forged = multi.target(&forged_headers, "acme").unwrap();
        assert_eq!(forged.target.company_id, "company-1");
        let forged = forged.selection.unwrap_err();
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let single = shop_state(&["company-1"]);
        let mismatched_headers = shop_headers(Some("company-unknown"));
        let mismatched = single.target(&mismatched_headers, "acme").unwrap();
        assert_eq!(mismatched.target.company_id, "company-1");
        let mismatched = mismatched.selection.unwrap_err();
        assert_eq!(mismatched.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(mismatched.kind, FailureKind::Conflict);
        let mut duplicate = shop_headers(Some("company-1"));
        duplicate.append(
            header::HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-2"),
        );
        assert_eq!(
            shop_err(multi.target(&duplicate, "acme")).kind,
            FailureKind::InvalidInput
        );
    }

    #[tokio::test]
    async fn unauthenticated_forged_or_ambiguous_selection_never_reveals_409() {
        let (state, calls) = gate_state(true);
        for company in [Some("company-unknown"), None] {
            let error = state
                .catalog_inner(&shop_headers(company), "acme", None)
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::Unauthenticated);
            assert_ne!(error.code, "WORK_CONTEXT_CHANGED");
            assert_ne!(error.code, "WORK_COMPANY_REQUIRED");
        }
        assert_eq!(calls.lock().unwrap().as_slice(), ["catalog", "catalog"]);
    }

    #[tokio::test]
    async fn authenticated_forged_or_ambiguous_selection_defers_then_conflicts() {
        let (state, calls) = gate_state(false);
        let forged = state
            .catalog_inner(&shop_headers(Some("company-unknown")), "acme", None)
            .await
            .unwrap_err();
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let ambiguous = state
            .catalog_inner(&shop_headers(None), "acme", None)
            .await
            .unwrap_err();
        assert_eq!(ambiguous.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(ambiguous.kind, FailureKind::Conflict);
        assert_eq!(calls.lock().unwrap().as_slice(), ["catalog", "catalog"]);
        calls.lock().unwrap().clear();
        assert!(
            state
                .catalog_inner(&shop_headers(Some("company-2")), "acme", None)
                .await
                .is_ok()
        );
        assert_eq!(calls.lock().unwrap().as_slice(), ["catalog"]);
    }

    #[tokio::test]
    async fn forged_command_selection_never_reaches_owner_action() {
        let body =
            br#"{"name":"Storefront","channelType":"web","configuration":{"storefront":"https://shop.example"}}"#;
        let mut headers = shop_headers(Some("company-unknown"));
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        headers.insert(
            header::HeaderName::from_static("idempotency-key"),
            HeaderValue::from_static("ecommerce-command-0001"),
        );
        let (state, calls) = gate_state(true);
        let error = state
            .create_channel_inner(&headers, "acme", None, body)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(calls.lock().unwrap().as_slice(), ["catalog"]);
        let (state, calls) = gate_state(false);
        let error = state
            .create_channel_inner(&headers, "acme", None, body)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(calls.lock().unwrap().as_slice(), ["catalog"]);
    }

    #[test]
    fn selection_404s_unknown_host_or_slug() {
        let known = shop_state(&["company-1"]);
        let mut wrong_host = shop_headers(Some("company-1"));
        wrong_host.insert(
            header::HOST,
            HeaderValue::from_static("unknown.example.test"),
        );
        assert_eq!(
            shop_err(known.target(&wrong_host, "acme")).code,
            "NOT_FOUND"
        );
        assert_eq!(
            shop_err(known.target(&shop_headers(Some("company-1")), "unknown")).code,
            "NOT_FOUND"
        );
        assert_eq!(
            shop_err(known.target(&shop_headers(None), "unknown")).code,
            "NOT_FOUND"
        );
    }
}
