//! Owner-local HTTP ingress for the native R3 Finance purpose-bound posting
//! prerequisites: the supply view + chart/account/period/rate creates and
//! the sales setup view + chart/account/period/rate/defaults creates and
//! defaults decide.
//!
//! Transport facts only: registered Host/Holding target with exact origin,
//! one bounded Idempotency-Key, bounded strict
//! `{expectedVersion:0,contextKey,input}` JSON and the retained `{data}`
//! envelope with `Cache-Control: private, no-store`. Account session,
//! Company scope, queued Finance authority, purchased-capability reads
//! (supply: `supply.receiving` + `finance.inventory-valuation`; sales:
//! strict `finance.sales-posting`), leases, the `contextKey` image and the
//! `finance_setup` writes stay behind the backend trait, composed by the
//! caller on its serializable Holding transaction.
use crate::adapters::finance_setup::{
    AccountResult, ChartResult, CreateAccountInput, CreateChartInput, CreatePeriodInput,
    PeriodResult,
};
use crate::adapters::native_r3_posting_prereq::{
    ConfirmRateInput, PostingAccountInput, PostingChartInput, PostingKind, PostingPeriodInput,
    PostingRateInput, PostingSalesDecisionInput, PostingSalesDefaultsInput, RateResult,
    SalesDefaultsDecisionInput, SalesDefaultsPrepareInput, SalesDefaultsResult, data_unavailable,
    parse_posting_decision_envelope, parse_posting_envelope,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, routing::post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type PostingPrereqHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

const BODY_LIMIT: usize = 64 * 1024;

pub struct PostingPrereqViewHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct PostingPrereqCreateHttpRequest<'a, I> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub context_key: &'a str,
    pub input: I,
}

/// Composition-owned session, authority, purchase, locks, `contextKey` and
/// owner-unit adapter. View methods return the exact retained view `Value`
/// (see `supply_view`/`sales_view`); create methods run the matching
/// `finance_setup` writer under the supplied key after the family guards.
pub trait PostingPrereqHttpBackend: Send + Sync {
    fn supply_prerequisites<'a>(
        &'a self,
        request: PostingPrereqViewHttpRequest<'a>,
    ) -> PostingPrereqHttpFuture<'a, Value>;

    fn sales_posting_setup<'a>(
        &'a self,
        request: PostingPrereqViewHttpRequest<'a>,
    ) -> PostingPrereqHttpFuture<'a, Value>;

    fn create_supply_chart<'a>(
        &'a self,
        request: PostingPrereqCreateHttpRequest<'a, CreateChartInput>,
    ) -> PostingPrereqHttpFuture<'a, ChartResult>;

    fn create_supply_account<'a>(
        &'a self,
        request: PostingPrereqCreateHttpRequest<'a, CreateAccountInput>,
    ) -> PostingPrereqHttpFuture<'a, AccountResult>;

    fn create_supply_period<'a>(
        &'a self,
        request: PostingPrereqCreateHttpRequest<'a, CreatePeriodInput>,
    ) -> PostingPrereqHttpFuture<'a, PeriodResult>;

    fn create_sales_chart<'a>(
        &'a self,
        request: PostingPrereqCreateHttpRequest<'a, CreateChartInput>,
    ) -> PostingPrereqHttpFuture<'a, ChartResult>;

    fn create_sales_account<'a>(
        &'a self,
        request: PostingPrereqCreateHttpRequest<'a, CreateAccountInput>,
    ) -> PostingPrereqHttpFuture<'a, AccountResult>;

    fn create_sales_period<'a>(
        &'a self,
        request: PostingPrereqCreateHttpRequest<'a, CreatePeriodInput>,
    ) -> PostingPrereqHttpFuture<'a, PeriodResult>;

    fn confirm_supply_rate<'a>(
        &'a self,
        request: PostingPrereqCreateHttpRequest<'a, ConfirmRateInput>,
    ) -> PostingPrereqHttpFuture<'a, RateResult>;

    fn confirm_sales_rate<'a>(
        &'a self,
        request: PostingPrereqCreateHttpRequest<'a, ConfirmRateInput>,
    ) -> PostingPrereqHttpFuture<'a, RateResult>;

    fn prepare_sales_defaults<'a>(
        &'a self,
        request: PostingPrereqCreateHttpRequest<'a, SalesDefaultsPrepareInput>,
    ) -> PostingPrereqHttpFuture<'a, SalesDefaultsResult>;

    fn decide_sales_defaults<'a>(
        &'a self,
        request: PostingPrereqCreateHttpRequest<'a, SalesDefaultsDecisionInput>,
        default_id: &'a str,
    ) -> PostingPrereqHttpFuture<'a, SalesDefaultsResult>;
}

pub struct PostingPrereqHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn PostingPrereqHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PostingPrereqOriginPolicy {
    Production,
    NonProduction,
}

pub struct PostingPrereqHttpState {
    targets: BTreeMap<(String, String), PostingPrereqHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a PostingPrereqHttpTarget,
    host: &'a str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PostingFamily {
    Supply,
    Sales,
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

fn key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn query_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_POSTING_PREREQUISITES_QUERY_INVALID",
        "The posting prerequisites routes take no query selector.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_POSTING_PREREQUISITES_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(query_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| query_invalid()))
        .transpose()
}

fn valid_origin(origin: &str, host: &str, policy: PostingPrereqOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == PostingPrereqOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn parse_query(raw: Option<&str>) -> Result<(), BusinessError> {
    match raw {
        None | Some("") => Ok(()),
        Some(_) => Err(query_invalid()),
    }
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

fn error_response(error: BusinessError) -> Response {
    let mut response = (
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

fn bounded(body: impl serde::Serialize) -> Response {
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

impl PostingPrereqHttpState {
    pub fn new(targets: Vec<PostingPrereqHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, PostingPrereqOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<PostingPrereqHttpTarget>,
        policy: PostingPrereqOriginPolicy,
    ) -> Result<Self, BusinessError> {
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
                || target.host.contains('/')
                || target.host.contains(':')
                || !valid_origin(&target.origin, &target.host, policy)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(configuration_invalid());
            }
        }
        if configured.is_empty() {
            return Err(configuration_invalid());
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
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    /// Exact GET handler used by the Router and owner tests.
    pub async fn supply_prerequisites(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .view_inner(headers, holding_slug, query_raw, PostingFamily::Supply)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    /// Exact GET handler used by the Router and owner tests.
    pub async fn sales_posting_setup(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .view_inner(headers, holding_slug, query_raw, PostingFamily::Sales)
            .await
        {
            Ok(data) => bounded(serde_json::json!({"data": data})),
            Err(error) => error_response(error),
        }
    }

    async fn view_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
        family: PostingFamily,
    ) -> Result<Value, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        let request = PostingPrereqViewHttpRequest {
            host: parsed.host,
            holding_slug: &parsed.target.holding_slug,
            headers,
        };
        match family {
            PostingFamily::Supply => parsed.target.backend.supply_prerequisites(request).await,
            PostingFamily::Sales => parsed.target.backend.sales_posting_setup(request).await,
        }
    }
}

async fn create_inner(
    state: &PostingPrereqHttpState,
    slug: &str,
    family: PostingFamily,
    kind: PostingKind,
    request: Request,
    path_id: Option<String>,
) -> Result<Value, BusinessError> {
    let (backend, host, holding_slug) = {
        let parsed = state.target(request.headers(), slug)?;
        (
            parsed.target.backend.clone(),
            parsed.target.host.to_owned(),
            parsed.target.holding_slug.clone(),
        )
    };
    parse_query(request.uri().query())?;
    let key = unique_header(request.headers(), "idempotency-key")
        .map_err(|_| key_required())?
        .filter(|value| !value.is_empty())
        .ok_or_else(key_required)
        .and_then(|value| CommandKey::new(value).map_err(|_| key_required()))?;
    let headers = request.headers().clone();
    let body = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| {
            BusinessError::invalid(
                "BODY_TOO_LARGE",
                "Use a smaller posting prerequisites request.",
            )
        })?;
    macro_rules! create_request {
        ($input:expr, $context_key:expr) => {
            PostingPrereqCreateHttpRequest {
                host: &host,
                holding_slug: &holding_slug,
                headers: &headers,
                key: &key,
                context_key: &$context_key,
                input: $input,
            }
        };
    }
    let value = match (family, kind) {
        (PostingFamily::Supply, PostingKind::Chart) => {
            let envelope: crate::adapters::native_r3_posting_prereq::PostingEnvelope<
                PostingChartInput,
            > = parse_posting_envelope(&body)?;
            let input = envelope.input.into_setup()?;
            serde_json::to_value(
                backend
                    .create_supply_chart(create_request!(input, envelope.context_key))
                    .await?,
            )
            .map_err(|_| data_unavailable())?
        }
        (PostingFamily::Supply, PostingKind::Account) => {
            let envelope: crate::adapters::native_r3_posting_prereq::PostingEnvelope<
                PostingAccountInput,
            > = parse_posting_envelope(&body)?;
            let input = envelope.input.into_setup()?;
            serde_json::to_value(
                backend
                    .create_supply_account(create_request!(input, envelope.context_key))
                    .await?,
            )
            .map_err(|_| data_unavailable())?
        }
        (PostingFamily::Supply, PostingKind::Period) => {
            let envelope: crate::adapters::native_r3_posting_prereq::PostingEnvelope<
                PostingPeriodInput,
            > = parse_posting_envelope(&body)?;
            let input = envelope.input.into_setup()?;
            serde_json::to_value(
                backend
                    .create_supply_period(create_request!(input, envelope.context_key))
                    .await?,
            )
            .map_err(|_| data_unavailable())?
        }
        (PostingFamily::Sales, PostingKind::Chart) => {
            let envelope: crate::adapters::native_r3_posting_prereq::PostingEnvelope<
                PostingChartInput,
            > = parse_posting_envelope(&body)?;
            let input = envelope.input.into_setup()?;
            serde_json::to_value(
                backend
                    .create_sales_chart(create_request!(input, envelope.context_key))
                    .await?,
            )
            .map_err(|_| data_unavailable())?
        }
        (PostingFamily::Sales, PostingKind::Account) => {
            let envelope: crate::adapters::native_r3_posting_prereq::PostingEnvelope<
                PostingAccountInput,
            > = parse_posting_envelope(&body)?;
            let input = envelope.input.into_setup()?;
            serde_json::to_value(
                backend
                    .create_sales_account(create_request!(input, envelope.context_key))
                    .await?,
            )
            .map_err(|_| data_unavailable())?
        }
        (PostingFamily::Sales, PostingKind::Period) => {
            let envelope: crate::adapters::native_r3_posting_prereq::PostingEnvelope<
                PostingPeriodInput,
            > = parse_posting_envelope(&body)?;
            let input = envelope.input.into_setup()?;
            serde_json::to_value(
                backend
                    .create_sales_period(create_request!(input, envelope.context_key))
                    .await?,
            )
            .map_err(|_| data_unavailable())?
        }
        (PostingFamily::Supply, PostingKind::Rate) => {
            let envelope: crate::adapters::native_r3_posting_prereq::PostingEnvelope<
                PostingRateInput,
            > = parse_posting_envelope(&body)?;
            let input = envelope.input.into_setup()?;
            serde_json::to_value(
                backend
                    .confirm_supply_rate(create_request!(input, envelope.context_key))
                    .await?,
            )
            .map_err(|_| data_unavailable())?
        }
        (PostingFamily::Sales, PostingKind::Rate) => {
            let envelope: crate::adapters::native_r3_posting_prereq::PostingEnvelope<
                PostingRateInput,
            > = parse_posting_envelope(&body)?;
            let input = envelope.input.into_setup()?;
            serde_json::to_value(
                backend
                    .confirm_sales_rate(create_request!(input, envelope.context_key))
                    .await?,
            )
            .map_err(|_| data_unavailable())?
        }
        (PostingFamily::Sales, PostingKind::Defaults) => {
            let envelope: crate::adapters::native_r3_posting_prereq::PostingEnvelope<
                PostingSalesDefaultsInput,
            > = parse_posting_envelope(&body)?;
            let input = envelope.input.into_setup()?;
            serde_json::to_value(
                backend
                    .prepare_sales_defaults(create_request!(input, envelope.context_key))
                    .await?,
            )
            .map_err(|_| data_unavailable())?
        }
        (PostingFamily::Sales, PostingKind::Decision) => {
            let default_id = path_id.as_deref().ok_or_else(missing)?;
            let envelope: crate::adapters::native_r3_posting_prereq::PostingDecisionEnvelope<
                PostingSalesDecisionInput,
            > = parse_posting_decision_envelope(&body)?;
            let input = envelope.input.into_setup()?;
            serde_json::to_value(
                backend
                    .decide_sales_defaults(create_request!(input, envelope.context_key), default_id)
                    .await?,
            )
            .map_err(|_| data_unavailable())?
        }
        _ => return Err(missing()),
    };
    Ok(value)
}

async fn create_response(
    state: Arc<PostingPrereqHttpState>,
    slug: String,
    family: PostingFamily,
    kind: PostingKind,
    request: Request,
) -> Response {
    create_response_with_id(state, slug, family, kind, request, None).await
}

async fn create_response_with_id(
    state: Arc<PostingPrereqHttpState>,
    slug: String,
    family: PostingFamily,
    kind: PostingKind,
    request: Request,
    path_id: Option<String>,
) -> Response {
    match create_inner(&state, &slug, family, kind, request, path_id).await {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

async fn supply_prerequisites_handler(
    State(state): State<Arc<PostingPrereqHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .supply_prerequisites(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn sales_posting_setup_handler(
    State(state): State<Arc<PostingPrereqHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .sales_posting_setup(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn supply_chart_handler(
    State(state): State<Arc<PostingPrereqHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    create_response(
        state,
        slug,
        PostingFamily::Supply,
        PostingKind::Chart,
        request,
    )
    .await
}

async fn supply_account_handler(
    State(state): State<Arc<PostingPrereqHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    create_response(
        state,
        slug,
        PostingFamily::Supply,
        PostingKind::Account,
        request,
    )
    .await
}

async fn supply_period_handler(
    State(state): State<Arc<PostingPrereqHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    create_response(
        state,
        slug,
        PostingFamily::Supply,
        PostingKind::Period,
        request,
    )
    .await
}

async fn sales_chart_handler(
    State(state): State<Arc<PostingPrereqHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    create_response(
        state,
        slug,
        PostingFamily::Sales,
        PostingKind::Chart,
        request,
    )
    .await
}

async fn sales_account_handler(
    State(state): State<Arc<PostingPrereqHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    create_response(
        state,
        slug,
        PostingFamily::Sales,
        PostingKind::Account,
        request,
    )
    .await
}

async fn sales_period_handler(
    State(state): State<Arc<PostingPrereqHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    create_response(
        state,
        slug,
        PostingFamily::Sales,
        PostingKind::Period,
        request,
    )
    .await
}

async fn supply_rate_handler(
    State(state): State<Arc<PostingPrereqHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    create_response(
        state,
        slug,
        PostingFamily::Supply,
        PostingKind::Rate,
        request,
    )
    .await
}

async fn sales_rate_handler(
    State(state): State<Arc<PostingPrereqHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    create_response(
        state,
        slug,
        PostingFamily::Sales,
        PostingKind::Rate,
        request,
    )
    .await
}

async fn sales_defaults_prepare_handler(
    State(state): State<Arc<PostingPrereqHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    create_response(
        state,
        slug,
        PostingFamily::Sales,
        PostingKind::Defaults,
        request,
    )
    .await
}

async fn sales_defaults_decide_handler(
    State(state): State<Arc<PostingPrereqHttpState>>,
    Path((slug, default_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    create_response_with_id(
        state,
        slug,
        PostingFamily::Sales,
        PostingKind::Decision,
        request,
        Some(default_id),
    )
    .await
}

/// Owner-local router; composition mounts it on the private native API and
/// repoints the commerce `posting-setup`/`sales-posting-setup` branches here.
pub fn posting_prerequisites_router(
    targets: Vec<PostingPrereqHttpTarget>,
) -> Result<Router, BusinessError> {
    posting_prerequisites_router_with_origin_policy(targets, PostingPrereqOriginPolicy::Production)
}

pub fn posting_prerequisites_router_with_origin_policy(
    targets: Vec<PostingPrereqHttpTarget>,
    policy: PostingPrereqOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = PostingPrereqHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/posting-setup/prerequisites",
            get(supply_prerequisites_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/posting-setup/charts",
            post(supply_chart_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/posting-setup/accounts",
            post(supply_account_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/posting-setup/periods",
            post(supply_period_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/posting-setup/rates",
            post(supply_rate_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup",
            get(sales_posting_setup_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup/charts",
            post(sales_chart_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup/accounts",
            post(sales_account_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup/periods",
            post(sales_period_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup/rates",
            post(sales_rate_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup/defaults",
            post(sales_defaults_prepare_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/commerce/sales-posting-setup/defaults/{default_id}/decide",
            post(sales_defaults_decide_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_posting_prereq::{
        PurchaseVerdict, SalesViewFacts, SupplyViewFacts, sales_require_command, sales_view,
        supply_require_command, supply_view,
    };

    const KEY: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const OTHER_KEY: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const ORIGIN: &str = "https://acme.jesadakorn.com";

    #[derive(Clone, Copy, PartialEq)]
    enum FakeMode {
        Ok,
        PurchaseDenied,
        SupplyContextChanged,
        SalesContextChanged,
    }

    struct FakeBackend {
        mode: FakeMode,
        calls: std::sync::Mutex<Vec<String>>,
    }

    impl FakeBackend {
        fn record(&self, value: String) {
            self.calls.lock().unwrap().push(value);
        }

        fn guard_supply(&self, kind: PostingKind, supplied: &str) -> Result<(), BusinessError> {
            match self.mode {
                FakeMode::PurchaseDenied => PurchaseVerdict::denied("PACKAGE_REQUIRED").require(),
                FakeMode::SupplyContextChanged => supply_require_command(
                    kind,
                    PurchaseVerdict::granted(),
                    false,
                    false,
                    OTHER_KEY,
                    supplied,
                ),
                _ => Ok(()),
            }
        }

        fn guard_sales(&self, kind: PostingKind, supplied: &str) -> Result<(), BusinessError> {
            match self.mode {
                FakeMode::PurchaseDenied => PurchaseVerdict::denied("PACKAGE_REQUIRED").require(),
                FakeMode::SalesContextChanged => {
                    sales_require_command(kind, PurchaseVerdict::granted(), OTHER_KEY, supplied)
                }
                _ => Ok(()),
            }
        }
    }

    fn chart_result() -> ChartResult {
        ChartResult {
            id: "chart-key-0001".into(),
            name: "Main".into(),
            base_currency: "THB".into(),
            accounting_basis: "IFRS".into(),
            company_id: "company-1".into(),
            version: 1,
        }
    }

    fn account_result() -> AccountResult {
        AccountResult {
            id: "acct-key-0001".into(),
            chart_id: "chart-1".into(),
            code: "1000".into(),
            name: "Cash".into(),
            category: "asset".into(),
            currency: "THB".into(),
            is_control: false,
            control_kind: "none".into(),
            company_id: "company-1".into(),
            version: 1,
        }
    }

    fn period_result() -> PeriodResult {
        PeriodResult {
            id: "period-key-0001".into(),
            name: "2026".into(),
            start_date: "2026-01-01".into(),
            end_date: "2026-12-31".into(),
            state: "open".into(),
            company_id: "company-1".into(),
            version: 0,
        }
    }

    impl PostingPrereqHttpBackend for FakeBackend {
        fn supply_prerequisites<'a>(
            &'a self,
            _request: PostingPrereqViewHttpRequest<'a>,
        ) -> PostingPrereqHttpFuture<'a, Value> {
            self.record("supply-view".into());
            Box::pin(async {
                supply_view(
                    &SupplyViewFacts {
                        company_id: "company-1".into(),
                        authority_ready: true,
                        purchase_history: true,
                        purchase_new_work: true,
                        can_write: true,
                        can_approve: false,
                        configured: false,
                        history: false,
                        context_key: KEY.into(),
                    },
                    &[],
                    &[],
                    &[],
                    &[],
                )
            })
        }

        fn sales_posting_setup<'a>(
            &'a self,
            _request: PostingPrereqViewHttpRequest<'a>,
        ) -> PostingPrereqHttpFuture<'a, Value> {
            self.record("sales-view".into());
            Box::pin(async {
                sales_view(
                    &SalesViewFacts {
                        company_id: "company-1".into(),
                        authority_ready: true,
                        purchase_history: true,
                        purchase_new_work: true,
                        purchase_settle_existing: false,
                        can_write: true,
                        can_approve: false,
                        current_user_id: "owner".into(),
                        person_user_ids: Vec::new(),
                        context_key: KEY.into(),
                    },
                    &[],
                    &[],
                    &[],
                    &[],
                    &[],
                )
            })
        }

        fn create_supply_chart<'a>(
            &'a self,
            request: PostingPrereqCreateHttpRequest<'a, CreateChartInput>,
        ) -> PostingPrereqHttpFuture<'a, ChartResult> {
            self.record(format!(
                "supply-chart:{}:{}:{}:{}:{}",
                request.key.as_str(),
                request.context_key,
                request.input.name,
                request.input.base_currency,
                request.input.accounting_basis
            ));
            Box::pin(async move {
                self.guard_supply(PostingKind::Chart, KEY)?;
                Ok(chart_result())
            })
        }

        fn create_supply_account<'a>(
            &'a self,
            request: PostingPrereqCreateHttpRequest<'a, CreateAccountInput>,
        ) -> PostingPrereqHttpFuture<'a, AccountResult> {
            self.record(format!("supply-account:{}", request.input.code));
            Box::pin(async move {
                self.guard_supply(PostingKind::Account, KEY)?;
                Ok(account_result())
            })
        }

        fn create_supply_period<'a>(
            &'a self,
            request: PostingPrereqCreateHttpRequest<'a, CreatePeriodInput>,
        ) -> PostingPrereqHttpFuture<'a, PeriodResult> {
            self.record(format!("supply-period:{}", request.input.name));
            Box::pin(async move {
                self.guard_supply(PostingKind::Period, KEY)?;
                Ok(period_result())
            })
        }

        fn create_sales_chart<'a>(
            &'a self,
            request: PostingPrereqCreateHttpRequest<'a, CreateChartInput>,
        ) -> PostingPrereqHttpFuture<'a, ChartResult> {
            self.record(format!(
                "sales-chart:{}:{}",
                request.key.as_str(),
                request.input.name
            ));
            Box::pin(async move {
                self.guard_sales(PostingKind::Chart, KEY)?;
                Ok(chart_result())
            })
        }

        fn create_sales_account<'a>(
            &'a self,
            request: PostingPrereqCreateHttpRequest<'a, CreateAccountInput>,
        ) -> PostingPrereqHttpFuture<'a, AccountResult> {
            self.record(format!("sales-account:{}", request.input.code));
            Box::pin(async move {
                self.guard_sales(PostingKind::Account, KEY)?;
                Ok(account_result())
            })
        }

        fn create_sales_period<'a>(
            &'a self,
            request: PostingPrereqCreateHttpRequest<'a, CreatePeriodInput>,
        ) -> PostingPrereqHttpFuture<'a, PeriodResult> {
            self.record(format!("sales-period:{}", request.input.name));
            Box::pin(async move {
                self.guard_sales(PostingKind::Period, KEY)?;
                Ok(period_result())
            })
        }

        fn confirm_supply_rate<'a>(
            &'a self,
            request: PostingPrereqCreateHttpRequest<'a, ConfirmRateInput>,
        ) -> PostingPrereqHttpFuture<'a, RateResult> {
            self.record(format!(
                "supply-rate:{}:{}:{}:{}:{}",
                request.key.as_str(),
                request.context_key,
                request.input.currency,
                request.input.currency_per_usd,
                request.input.note
            ));
            Box::pin(async move {
                self.guard_supply(PostingKind::Rate, KEY)?;
                Ok(RateResult {
                    id: "fx-key-0001".into(),
                    currency: request.input.currency.clone(),
                    effective_date: request.input.effective_date.clone(),
                    currency_per_usd: request.input.currency_per_usd.clone(),
                    confirmed_at: 100,
                })
            })
        }

        fn confirm_sales_rate<'a>(
            &'a self,
            request: PostingPrereqCreateHttpRequest<'a, ConfirmRateInput>,
        ) -> PostingPrereqHttpFuture<'a, RateResult> {
            self.record(format!(
                "sales-rate:{}:{}",
                request.input.currency, request.input.effective_date
            ));
            Box::pin(async move {
                self.guard_sales(PostingKind::Rate, KEY)?;
                Ok(RateResult {
                    id: "fx-key-0002".into(),
                    currency: request.input.currency.clone(),
                    effective_date: request.input.effective_date.clone(),
                    currency_per_usd: request.input.currency_per_usd.clone(),
                    confirmed_at: 200,
                })
            })
        }

        fn prepare_sales_defaults<'a>(
            &'a self,
            request: PostingPrereqCreateHttpRequest<'a, SalesDefaultsPrepareInput>,
        ) -> PostingPrereqHttpFuture<'a, SalesDefaultsResult> {
            self.record(format!(
                "sales-defaults:{}:{}:{}:{}:{:?}:{}",
                request.input.chart_id,
                request.input.currency,
                request.input.receivable_account_id,
                request.input.revenue_account_id,
                request.input.tax_account_id,
                request.input.reason
            ));
            Box::pin(async move {
                self.guard_sales(PostingKind::Defaults, KEY)?;
                Ok(SalesDefaultsResult {
                    id: "sales-defaults-key-0001".into(),
                    status: "draft".into(),
                    version: 1,
                })
            })
        }

        fn decide_sales_defaults<'a>(
            &'a self,
            request: PostingPrereqCreateHttpRequest<'a, SalesDefaultsDecisionInput>,
            default_id: &'a str,
        ) -> PostingPrereqHttpFuture<'a, SalesDefaultsResult> {
            self.record(format!(
                "sales-decide:{}:{}:{}:{}",
                default_id,
                request.input.expected_version,
                request.input.action,
                request.input.reason
            ));
            let default_id = default_id.to_owned();
            Box::pin(async move {
                self.guard_sales(PostingKind::Decision, KEY)?;
                Ok(SalesDefaultsResult {
                    status: if request.input.action == "approve" {
                        "approved".into()
                    } else {
                        "rejected".into()
                    },
                    id: default_id,
                    version: request.input.expected_version + 1,
                })
            })
        }
    }

    fn fake_state(mode: FakeMode) -> (Arc<FakeBackend>, Arc<PostingPrereqHttpState>) {
        let backend = Arc::new(FakeBackend {
            mode,
            calls: std::sync::Mutex::new(Vec::new()),
        });
        let state = Arc::new(
            PostingPrereqHttpState::new(vec![PostingPrereqHttpTarget {
                host: "acme.jesadakorn.com".into(),
                holding_slug: "acme".into(),
                origin: ORIGIN.into(),
                backend: backend.clone(),
            }])
            .unwrap(),
        );
        (backend, state)
    }

    fn get_request(uri: &str) -> Request {
        Request::builder()
            .method("GET")
            .uri(uri)
            .header("host", "acme.jesadakorn.com")
            .header("origin", ORIGIN)
            .body(erpx_platform_runtime_server::public::http_support::body::Body::empty())
            .unwrap()
    }

    fn post_request(key: Option<&str>, uri: &str, body: &str) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .uri(uri)
            .header("host", "acme.jesadakorn.com")
            .header("origin", ORIGIN)
            .header("content-type", "application/json");
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder
            .body(
                erpx_platform_runtime_server::public::http_support::body::Body::from(
                    body.to_owned(),
                ),
            )
            .unwrap()
    }

    async fn payload(response: Response) -> (StatusCode, serde_json::Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn payload_text(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn chart_body() -> String {
        format!(
            r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"name":" Main ","baseCurrency":"thb"}}}}"#
        )
    }

    fn period_body() -> String {
        format!(
            r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"name":"2026","startDate":"2026-01-01","endDate":"2026-12-31"}}}}"#
        )
    }

    fn rate_body() -> String {
        format!(
            r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"currency":"THB","effectiveDate":"2026-01-02","currencyPerUsd":"36.5000","note":" Opening "}}}}"#
        )
    }

    fn defaults_body() -> String {
        format!(
            r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"chartId":"c1","currency":"thb","receivableAccountId":"a1","revenueAccountId":"a2","reason":" Primary sales ledger "}}}}"#
        )
    }

    fn decision_body() -> String {
        format!(
            r#"{{"contextKey":"{KEY}","input":{{"expectedVersion":1,"action":"reject","reason":" Reviewed and rejected "}}}}"#
        )
    }

    #[test]
    fn router_requires_exact_distinct_registered_targets() {
        let backend: Arc<dyn PostingPrereqHttpBackend> = Arc::new(FakeBackend {
            mode: FakeMode::Ok,
            calls: std::sync::Mutex::new(Vec::new()),
        });
        let target = || PostingPrereqHttpTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: backend.clone(),
        };
        assert!(posting_prerequisites_router(vec![target()]).is_ok());
        assert!(posting_prerequisites_router(vec![target(), target()]).is_err());
        assert!(posting_prerequisites_router(vec![]).is_err());
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".into();
        assert!(posting_prerequisites_router(vec![misorigined]).is_err());
    }

    #[tokio::test]
    async fn get_views_return_data_envelope_and_no_store() {
        let (_backend, state) = fake_state(FakeMode::Ok);
        let response = supply_prerequisites_handler(
            State(state.clone()),
            Path("acme".to_owned()),
            get_request("/api/v1/holdings/acme/commerce/posting-setup/prerequisites"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let (_status, value) = payload(response).await;
        assert_eq!(value["data"]["available"], true);
        assert_eq!(value["data"]["contextKey"], KEY);
        assert_eq!(value["data"]["canCreateChart"], true);
        assert_eq!(value["data"]["canConfirmRate"], false);

        let response = sales_posting_setup_handler(
            State(state),
            Path("acme".to_owned()),
            get_request("/api/v1/holdings/acme/commerce/sales-posting-setup"),
        )
        .await;
        let (_status, value) = payload(response).await;
        assert_eq!(value["data"]["available"], true);
        assert_eq!(value["data"]["canPrepareDefaults"], true);
        assert_eq!(value["data"]["defaults"], serde_json::json!([]));
    }

    #[tokio::test]
    async fn post_supply_chart_forwards_key_context_and_normalized_input() {
        let (backend, state) = fake_state(FakeMode::Ok);
        let response = supply_chart_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(
                Some("chart-key-0001"),
                "/api/v1/holdings/acme/commerce/posting-setup/charts",
                &chart_body(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let (_status, value) = payload(response).await;
        assert_eq!(value["data"]["id"], "chart-key-0001");
        assert_eq!(value["data"]["baseCurrency"], "THB");
        assert_eq!(value["data"]["version"], 1);
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            [format!("supply-chart:chart-key-0001:{KEY}:Main:THB:IFRS")]
        );
    }

    #[tokio::test]
    async fn post_requires_idempotency_key_before_body() {
        let (backend, state) = fake_state(FakeMode::Ok);
        let response = supply_chart_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(
                None,
                "/api/v1/holdings/acme/commerce/posting-setup/charts",
                &chart_body(),
            ),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert!(backend.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn post_envelope_rejections_pin_codes() {
        let cases: Vec<(String, bool, &str)> = vec![
            ("{".into(), false, "INVALID_JSON"),
            (
                format!(
                    r#"{{"expectedVersion":1,"contextKey":"{KEY}","input":{{"name":"Main","baseCurrency":"THB"}}}}"#
                ),
                true,
                "VALIDATION_FAILED",
            ),
            (
                format!(
                    r#"{{"expectedVersion":0,"contextKey":"not-hex","input":{{"name":"Main","baseCurrency":"THB"}}}}"#
                ),
                true,
                "VALIDATION_FAILED",
            ),
            (
                format!(
                    r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"name":"Main","baseCurrency":"THB","bogus":1}}}}"#
                ),
                true,
                "VALIDATION_FAILED",
            ),
        ];
        for (body, _unused, code) in cases {
            let (backend, state) = fake_state(FakeMode::Ok);
            let response = supply_chart_handler(
                State(state),
                Path("acme".to_owned()),
                post_request(
                    Some("chart-key-0001"),
                    "/api/v1/holdings/acme/commerce/posting-setup/charts",
                    &body,
                ),
            )
            .await;
            let (status, value) = payload(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            assert_eq!(value["error"]["code"], code, "{body}");
            assert!(backend.calls.lock().unwrap().is_empty(), "{body}");
        }
    }

    #[tokio::test]
    async fn post_guard_failures_pin_status_and_code() {
        let (backend, state) = fake_state(FakeMode::SalesContextChanged);
        let response = sales_period_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(
                Some("period-key-0001"),
                "/api/v1/holdings/acme/commerce/sales-posting-setup/periods",
                &period_body(),
            ),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(value["error"]["code"], "SALES_POSTING_CONTEXT_CHANGED");
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            ["sales-period:2026"]
        );

        let (_backend, state) = fake_state(FakeMode::PurchaseDenied);
        let response = supply_chart_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(
                Some("chart-key-0001"),
                "/api/v1/holdings/acme/commerce/posting-setup/charts",
                &chart_body(),
            ),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "PACKAGE_REQUIRED");
        assert_eq!(
            value["error"]["message"],
            "This package does not permit the requested work."
        );

        let (_backend, state) = fake_state(FakeMode::SupplyContextChanged);
        let response = supply_chart_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(
                Some("chart-key-0001"),
                "/api/v1/holdings/acme/commerce/posting-setup/charts",
                &chart_body(),
            ),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(value["error"]["code"], "COMMERCE_POSTING_CONTEXT_CHANGED");
    }

    #[tokio::test]
    async fn post_rejects_foreign_origin_and_query() {
        let (_backend, state) = fake_state(FakeMode::Ok);
        let mut request = post_request(
            Some("chart-key-0001"),
            "/api/v1/holdings/acme/commerce/posting-setup/charts",
            &chart_body(),
        );
        request.headers_mut().insert(
            "origin",
            HeaderValue::from_static("https://evil.example.com"),
        );
        let response = supply_chart_handler(State(state), Path("acme".to_owned()), request).await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");

        let (_backend, state) = fake_state(FakeMode::Ok);
        let response = supply_chart_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(
                Some("chart-key-0001"),
                "/api/v1/holdings/acme/commerce/posting-setup/charts?x=1",
                &chart_body(),
            ),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value["error"]["code"],
            "FINANCE_POSTING_PREREQUISITES_QUERY_INVALID"
        );
    }

    #[tokio::test]
    async fn post_rates_forward_key_context_and_normalized_input() {
        let (backend, state) = fake_state(FakeMode::Ok);
        let response = supply_rate_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(
                Some("rate-key-0001"),
                "/api/v1/holdings/acme/commerce/posting-setup/rates",
                &rate_body(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let (_status, value) = payload(response).await;
        assert_eq!(value["data"]["id"], "fx-key-0001");
        assert_eq!(value["data"]["currency"], "THB");
        assert_eq!(value["data"]["effectiveDate"], "2026-01-02");
        assert_eq!(value["data"]["currencyPerUsd"], "36.5000");
        assert_eq!(value["data"]["confirmedAt"], 100);
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            [format!(
                "supply-rate:rate-key-0001:{KEY}:THB:36.5000:Opening"
            )]
        );

        let (backend, state) = fake_state(FakeMode::Ok);
        let response = sales_rate_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(
                Some("rate-key-0002"),
                "/api/v1/holdings/acme/commerce/sales-posting-setup/rates",
                &rate_body(),
            ),
        )
        .await;
        let (_status, value) = payload(response).await;
        assert_eq!(value["data"]["id"], "fx-key-0002");
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            ["sales-rate:THB:2026-01-02"]
        );
    }

    #[tokio::test]
    async fn post_defaults_prepare_and_decide_forward_inputs() {
        let (backend, state) = fake_state(FakeMode::Ok);
        let response = sales_defaults_prepare_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(
                Some("defaults-key-0001"),
                "/api/v1/holdings/acme/commerce/sales-posting-setup/defaults",
                &defaults_body(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let (_status, value) = payload(response).await;
        assert_eq!(value["data"]["id"], "sales-defaults-key-0001");
        assert_eq!(value["data"]["status"], "draft");
        assert_eq!(value["data"]["version"], 1);
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            ["sales-defaults:c1:THB:a1:a2:None:Primary sales ledger"]
        );

        let (backend, state) = fake_state(FakeMode::Ok);
        let response = sales_defaults_decide_handler(
            State(state),
            Path(("acme".to_owned(), "default-1".to_owned())),
            post_request(
                Some("decide-key-0001"),
                "/api/v1/holdings/acme/commerce/sales-posting-setup/defaults/default-1/decide",
                &decision_body(),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let (_status, value) = payload(response).await;
        assert_eq!(value["data"]["id"], "default-1");
        assert_eq!(value["data"]["status"], "rejected");
        assert_eq!(value["data"]["version"], 2);
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            ["sales-decide:default-1:1:reject:Reviewed and rejected"]
        );
    }

    #[tokio::test]
    async fn post_rate_and_decision_envelope_rejections_pin_codes() {
        let cases: Vec<(&str, String, &str)> = vec![
            (
                "sales-rate-usd",
                format!(
                    r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"currency":"USD","effectiveDate":"2026-01-02","currencyPerUsd":"1"}}}}"#
                ),
                "VALIDATION_FAILED",
            ),
            (
                "sales-rate-lowercase",
                format!(
                    r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"currency":"thb","effectiveDate":"2026-01-02","currencyPerUsd":"36.5"}}}}"#
                ),
                "VALIDATION_FAILED",
            ),
            (
                "prepare-short-reason",
                format!(
                    r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"chartId":"c1","currency":"THB","receivableAccountId":"a1","revenueAccountId":"a2","reason":"short"}}}}"#
                ),
                "VALIDATION_FAILED",
            ),
        ];
        for (label, body, code) in &cases {
            let (backend, state) = fake_state(FakeMode::Ok);
            let handler = match *label {
                "sales-rate-usd" | "sales-rate-lowercase" => {
                    sales_rate_handler(
                        State(state),
                        Path("acme".to_owned()),
                        post_request(Some("rate-key-0001"), "/rates", body),
                    )
                    .await
                }
                _ => {
                    sales_defaults_prepare_handler(
                        State(state),
                        Path("acme".to_owned()),
                        post_request(Some("defaults-key-0001"), "/defaults", body),
                    )
                    .await
                }
            };
            let (status, value) = payload(handler).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{label}");
            assert_eq!(value["error"]["code"], *code, "{label}");
            assert!(backend.calls.lock().unwrap().is_empty(), "{label}");
        }

        // Decision envelope rejects a top-level expectedVersion (strict,
        // no envelope version field in TS `salesPostingDecisionSchema`).
        let (backend, state) = fake_state(FakeMode::Ok);
        let body = format!(
            r#"{{"expectedVersion":0,"contextKey":"{KEY}","input":{{"expectedVersion":1,"action":"approve","reason":"Reviewed and approved"}}}}"#
        );
        let response = sales_defaults_decide_handler(
            State(state),
            Path(("acme".to_owned(), "default-1".to_owned())),
            post_request(Some("decide-key-0001"), "/decide", &body),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "VALIDATION_FAILED");
        assert!(backend.calls.lock().unwrap().is_empty());

        // Missing Idempotency-Key is rejected before the body on new routes.
        let (backend, state) = fake_state(FakeMode::Ok);
        let response = sales_defaults_prepare_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(None, "/defaults", &defaults_body()),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert!(backend.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn post_rate_and_decide_guard_failures_pin_status_and_code() {
        let (_backend, state) = fake_state(FakeMode::PurchaseDenied);
        let response = sales_rate_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(
                Some("rate-key-0001"),
                "/api/v1/holdings/acme/commerce/sales-posting-setup/rates",
                &rate_body(),
            ),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "PACKAGE_REQUIRED");

        let (_backend, state) = fake_state(FakeMode::PurchaseDenied);
        let response = sales_defaults_decide_handler(
            State(state),
            Path(("acme".to_owned(), "default-1".to_owned())),
            post_request(
                Some("decide-key-0001"),
                "/api/v1/holdings/acme/commerce/sales-posting-setup/defaults/default-1/decide",
                &decision_body(),
            ),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "PACKAGE_REQUIRED");

        let (_backend, state) = fake_state(FakeMode::SalesContextChanged);
        let response = sales_defaults_prepare_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(
                Some("defaults-key-0001"),
                "/api/v1/holdings/acme/commerce/sales-posting-setup/defaults",
                &defaults_body(),
            ),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(value["error"]["code"], "SALES_POSTING_CONTEXT_CHANGED");

        let (_backend, state) = fake_state(FakeMode::SupplyContextChanged);
        let response = supply_rate_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(
                Some("rate-key-0001"),
                "/api/v1/holdings/acme/commerce/posting-setup/rates",
                &rate_body(),
            ),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(value["error"]["code"], "COMMERCE_POSTING_CONTEXT_CHANGED");
    }

    #[test]
    fn origin_policy_variant_pins_localhost_3443_rules() {
        let backend: Arc<dyn PostingPrereqHttpBackend> = Arc::new(FakeBackend {
            mode: FakeMode::Ok,
            calls: std::sync::Mutex::new(Vec::new()),
        });
        let target = |host: &str, origin: &str| PostingPrereqHttpTarget {
            host: host.into(),
            holding_slug: "acme".into(),
            origin: origin.into(),
            backend: backend.clone(),
        };
        // The variant is the policy-carrying builder behind the mounted
        // plain router (Production); NonProduction additionally accepts
        // the dev origin https://{host}:3443 on *.erpx.localhost hosts.
        assert!(
            posting_prerequisites_router_with_origin_policy(
                vec![target(
                    "acme.erpx.localhost",
                    "https://acme.erpx.localhost:3443"
                )],
                PostingPrereqOriginPolicy::NonProduction,
            )
            .is_ok()
        );
        assert!(
            posting_prerequisites_router_with_origin_policy(
                vec![target(
                    "acme.erpx.localhost",
                    "https://acme.erpx.localhost:3443"
                )],
                PostingPrereqOriginPolicy::Production,
            )
            .is_err()
        );
        assert!(
            posting_prerequisites_router_with_origin_policy(
                vec![target(
                    "acme.jesadakorn.com",
                    "https://acme.jesadakorn.com:3443"
                )],
                PostingPrereqOriginPolicy::NonProduction,
            )
            .is_err()
        );
        assert!(
            posting_prerequisites_router_with_origin_policy(
                vec![target("acme.erpx.localhost", "https://acme.erpx.localhost")],
                PostingPrereqOriginPolicy::NonProduction,
            )
            .is_ok()
        );
        assert!(
            posting_prerequisites_router(vec![target(
                "acme.erpx.localhost",
                "https://acme.erpx.localhost:3443"
            )])
            .is_err()
        );
    }

    #[tokio::test]
    async fn exact_error_bodies_pin_ts_messages() {
        // Foreign Origin on a view: 403 ORIGIN_FORBIDDEN, TS bridge message.
        let (_backend, state) = fake_state(FakeMode::Ok);
        let mut request = get_request("/api/v1/holdings/acme/commerce/posting-setup/prerequisites");
        request.headers_mut().insert(
            "origin",
            HeaderValue::from_static("https://evil.example.com"),
        );
        let response =
            supply_prerequisites_handler(State(state), Path("acme".to_owned()), request).await;
        let (status, text) = payload_text(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            text,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );

        // Unknown Holding target: 404 NOT_FOUND.
        let (_backend, state) = fake_state(FakeMode::Ok);
        let response = supply_prerequisites_handler(
            State(state),
            Path("unknown".to_owned()),
            get_request("/api/v1/holdings/unknown/commerce/posting-setup/prerequisites"),
        )
        .await;
        let (status, text) = payload_text(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            text,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );

        // Query selector on a view: 422 FINANCE_POSTING_PREREQUISITES_QUERY_INVALID.
        let (_backend, state) = fake_state(FakeMode::Ok);
        let response = sales_posting_setup_handler(
            State(state),
            Path("acme".to_owned()),
            get_request("/api/v1/holdings/acme/commerce/sales-posting-setup?x=1"),
        )
        .await;
        let (status, text) = payload_text(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            text,
            r#"{"error":{"code":"FINANCE_POSTING_PREREQUISITES_QUERY_INVALID","message":"The posting prerequisites routes take no query selector."}}"#
        );

        // Missing Idempotency-Key: 422 COMMAND_KEY_REQUIRED before the body.
        let (_backend, state) = fake_state(FakeMode::Ok);
        let response = supply_chart_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(None, "/charts", &chart_body()),
        )
        .await;
        let (status, text) = payload_text(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            text,
            r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#
        );

        // Malformed JSON: 422 INVALID_JSON.
        let (_backend, state) = fake_state(FakeMode::Ok);
        let response = supply_chart_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(Some("chart-key-0001"), "/charts", "{"),
        )
        .await;
        let (status, text) = payload_text(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            text,
            r#"{"error":{"code":"INVALID_JSON","message":"Use valid JSON."}}"#
        );

        // Envelope expectedVersion: 422 VALIDATION_FAILED.
        let (_backend, state) = fake_state(FakeMode::Ok);
        let body = format!(
            r#"{{"expectedVersion":1,"contextKey":"{KEY}","input":{{"name":"Main","baseCurrency":"THB"}}}}"#
        );
        let response = supply_chart_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(Some("chart-key-0001"), "/charts", &body),
        )
        .await;
        let (status, text) = payload_text(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            text,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"expectedVersion must be 0."}}"#
        );

        // Supply context changed: 409 COMMERCE_POSTING_CONTEXT_CHANGED.
        let (_backend, state) = fake_state(FakeMode::SupplyContextChanged);
        let response = supply_chart_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(Some("chart-key-0001"), "/charts", &chart_body()),
        )
        .await;
        let (status, text) = payload_text(response).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            text,
            r#"{"error":{"code":"COMMERCE_POSTING_CONTEXT_CHANGED","message":"The selected work context or posting references changed. Keep the draft and review the current prerequisites."}}"#
        );

        // Sales context changed: 409 SALES_POSTING_CONTEXT_CHANGED.
        let (_backend, state) = fake_state(FakeMode::SalesContextChanged);
        let response = sales_period_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(Some("period-key-0001"), "/periods", &period_body()),
        )
        .await;
        let (status, text) = payload_text(response).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(
            text,
            r#"{"error":{"code":"SALES_POSTING_CONTEXT_CHANGED","message":"The selected Finance context or posting references changed. Keep the draft and review the current setup."}}"#
        );
    }

    #[tokio::test]
    async fn exact_success_body_pin_for_chart_create() {
        let (_backend, state) = fake_state(FakeMode::Ok);
        let response = supply_chart_handler(
            State(state),
            Path("acme".to_owned()),
            post_request(Some("chart-key-0001"), "/charts", &chart_body()),
        )
        .await;
        let (status, value) = payload(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            value,
            serde_json::json!({"data":{"id":"chart-key-0001","name":"Main","baseCurrency":"THB","accountingBasis":"IFRS","companyId":"company-1","version":1}})
        );
    }
}
