//! Owner-local HTTP ingress for the Billing seat-forecast baseline read.
//!
//! This is the native authority for `GET
//! /api/v1/holdings/{holding_slug}/billing/forecast`. Transport facts only:
//! exact registered Host/Holding target, exact browser Origin, bounded query
//! and business-error mapping. The Account/Platform session and current
//! Holding authority are composition responsibilities supplied through the
//! backend trait. The SQL lives in [`crate::adapters::forecast_read`], which
//! the composition backend calls on a Control connection; this handler never
//! prepares or executes SQL and never reads a Holding database.
use crate::domain::forecast_read::{SeatForecastBaseline, target_holding};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type BillingForecastHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BillingForecastHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// Platform selection of a customer Holding on the ERPX (`erpx`) surface.
    /// Bounded here and applied by composition when it builds the actor and
    /// acquires the Control connection; never taken from a browser header.
    pub platform_customer: Option<HoldingId>,
}

#[derive(Clone, Debug)]
pub struct BillingForecastHttpResponse {
    /// Exact `SeatForecastBaseline` wire payload.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

/// Composition owns the session, authority and Control connection.
pub trait BillingForecastHttpBackend: Send + Sync {
    fn forecast<'a>(
        &'a self,
        request: BillingForecastHttpRequest<'a>,
    ) -> BillingForecastHttpFuture<'a, BillingForecastHttpResponse>;
}

pub struct BillingForecastHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BillingForecastHttpBackend>,
}

pub struct BillingForecastHttpState {
    targets: BTreeMap<(String, String, String), BillingForecastHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingForecastHttpTarget,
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

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "BILLING_FORECAST_REQUEST_INVALID",
        "Use one bounded Billing forecast request.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_FORECAST_SOURCE_INVALID",
        "The native Billing forecast response is unavailable.",
    )
}

fn platform_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FORBIDDEN",
        "Platform billing permission required.",
    )
}

/// The platform read is addressed to the ERPX (`erpx`) Holding surface with an
/// explicit customer `holdingId`, mirroring the established native Billing
/// workspace selection. The owner bounds the selector before composition sees
/// it: `h003` is the ERPX management workspace, never a customer forecast, and
/// `target_holding` maps it to the same `HOLDING_REQUIRED` failure the retained
/// platform transport returned. Every other surface rejects any query.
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
    let id = query
        .strip_prefix("holdingId=")
        .ok_or_else(request_invalid)?;
    if id.is_empty()
        || id.chars().count() > 64
        || !id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        })
    {
        return Err(request_invalid());
    }
    target_holding(id).map(Some)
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

impl BillingForecastHttpState {
    pub fn new(targets: Vec<BillingForecastHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.company_id.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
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
                    "BILLING_FORECAST_HTTP_CONFIGURATION_INVALID",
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
        let selected = requested.and_then(|company| {
            self.targets.get(&(
                host.to_owned(),
                holding_slug.to_owned(),
                company.to_owned(),
            ))
        });
        let target = match selected {
            Some(target) => target,
            None => {
                let mut candidates = self
                    .targets
                    .iter()
                    .filter(|((h, s, _), _)| h == host && s == holding_slug);
                let (_, target) = candidates.next().ok_or_else(missing)?;
                if candidates.next().is_some() {
                    return Err(if requested.is_some() {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_CONTEXT_CHANGED",
                            "Your work role changed. Reload and review before submitting.",
                        )
                    } else {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_COMPANY_REQUIRED",
                            "Select the Company before reading this Holding workspace.",
                        )
                    });
                }
                target
            }
        };
        if unique_header(headers, "origin")?.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn forecast(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self.forecast_inner(headers, holding_slug, query).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn forecast_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Result<Response, BusinessError> {
        let customer = platform_customer(query, holding_slug)?;
        let target = self.target(headers, holding_slug)?;
        let response = target
            .target
            .backend
            .forecast(BillingForecastHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                platform_customer: customer.clone(),
            })
            .await?;
        if !response.context.is_object() {
            return Err(source_invalid());
        }
        // The platform role is authority, never a request header. Composition
        // resolves it from the live session/assignment and renders it into the
        // context; the owner checks that rendered role before returning the
        // customer forecast. The holding-owner boundary stays in the owner
        // actor policy used by the composition backend.
        if customer.is_some() {
            let role = response
                .context
                .get("role")
                .and_then(serde_json::Value::as_str);
            if !matches!(role, Some("platform_admin" | "platform_auditor"))
                || response.context.get("platform").and_then(serde_json::Value::as_bool) != Some(true)
            {
                return Err(platform_forbidden());
            }
        }
        // Round-trip the complete wire payload through the owner domain. An
        // extra, missing or renamed field fails closed instead of being
        // silently projected into a partial client shape.
        let baseline: SeatForecastBaseline =
            serde_json::from_value(response.data).map_err(|_| source_invalid())?;
        if baseline.model != "seat_what_if"
            || !matches!(
                baseline.storage.coverage.as_str(),
                "measured" | "partial" | "unavailable"
            )
        {
            return Err(source_invalid());
        }
        Ok(json_response(
            StatusCode::OK,
            json!({"data": baseline, "context": response.context}),
        ))
    }
}

async fn forecast_handler(
    State(state): State<Arc<BillingForecastHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    state
        .forecast(request.headers(), &holding_slug, query.as_deref())
        .await
}

pub fn billing_forecast_router(
    targets: Vec<BillingForecastHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingForecastHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/forecast",
            get(forecast_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::forecast_read::baseline;
    use erpx_platform_shared_server::public::HoldingId;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        data: Value,
        context: Value,
        error: Option<BusinessError>,
    }

    impl BillingForecastHttpBackend for Fake {
        fn forecast<'a>(
            &'a self,
            request: BillingForecastHttpRequest<'a>,
        ) -> BillingForecastHttpFuture<'a, BillingForecastHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request
                        .platform_customer
                        .as_ref()
                        .map(HoldingId::as_str)
                        .unwrap_or("-")
                ));
                if let Some(error) = &self.error {
                    return Err(error.clone());
                }
                Ok(BillingForecastHttpResponse {
                    data: self.data.clone(),
                    context: self.context.clone(),
                })
            })
        }
    }

    fn baseline_value() -> Value {
        serde_json::to_value(
            baseline(
                &HoldingId::new("h001").unwrap(),
                1_700_000_000_000,
                None,
                None,
                None,
            )
            .unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn routes_by_context_company_and_rejects_closed() {
        fn company_target(company_id: &str) -> BillingForecastHttpTarget {
            BillingForecastHttpTarget {
                host: "holding.erpxbrowser.test:3102".into(),
                holding_slug: "acme".into(),
                company_id: company_id.into(),
                origin: "http://127.0.0.1:3102".into(),
                backend: Arc::new(Fake {
                    seen: Mutex::new(Vec::new()),
                    data: baseline_value(),
                    context: json!({"userId": "admin"}),
                    error: None,
                }),
            }
        }
        fn company_headers(company: Option<&str>) -> HeaderMap {
            let mut headers = headers(Some("http://127.0.0.1:3102"));
            if let Some(company) = company {
                headers.insert("x-erpx-context-company", company.parse().unwrap());
            }
            headers
        }
        let state = BillingForecastHttpState::new(vec![
            company_target("acme-co"),
            company_target("beacon-co"),
        ])
        .unwrap();
        let beacon_headers = company_headers(Some("beacon-co"));
        let parsed = state.target(&beacon_headers, "acme").unwrap();
        assert_eq!(parsed.target.company_id, "beacon-co");
        let acme_headers = company_headers(Some("acme-co"));
        let parsed = state.target(&acme_headers, "acme").unwrap();
        assert_eq!(parsed.target.company_id, "acme-co");
        let error = state
            .target(&company_headers(Some("other-co")), "acme")
            .err()
            .unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let error = state.target(&company_headers(None), "acme").err().unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_COMPANY_REQUIRED");
    }

    fn state(data: Value) -> (BillingForecastHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            data,
            context: json!({"userId": "admin"}),
            error: None,
        });
        let state = BillingForecastHttpState::new(vec![BillingForecastHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        (state, fake)
    }

    fn platform_state(context: Value) -> (BillingForecastHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            data: baseline_value(),
            context,
            error: None,
        });
        let state = BillingForecastHttpState::new(vec![BillingForecastHttpTarget {
            host: "erpx-internal.jesadakorn.com".into(),
            holding_slug: "erpx".into(),
            company_id: "acme-co".into(),
            origin: "https://erpx-internal.jesadakorn.com".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        (state, fake)
    }

    fn headers(origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        headers
    }

    fn platform_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "erpx-internal.jesadakorn.com".parse().unwrap());
        headers.insert(
            "origin",
            "https://erpx-internal.jesadakorn.com".parse().unwrap(),
        );
        headers
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN_FORBIDDEN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");
    const REQUEST_INVALID: (&str, &str) = (
        "BILLING_FORECAST_REQUEST_INVALID",
        "Use one bounded Billing forecast request.",
    );
    const SOURCE_INVALID: (&str, &str) = (
        "BILLING_FORECAST_SOURCE_INVALID",
        "The native Billing forecast response is unavailable.",
    );
    const HOLDING_REQUIRED: (&str, &str) = ("HOLDING_REQUIRED", "Select a Customer Holding.");
    const PLATFORM_FORBIDDEN: (&str, &str) = ("FORBIDDEN", "Platform billing permission required.");
    const CONFIGURATION_INVALID: (&str, &str) = (
        "BILLING_FORECAST_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    );
    // `baseline(h001, 1_700_000_000_000, None, None, None)` in Bangkok time:
    // sourceMonth 2023-11, forecastMonth 2023-12, measured seats/storage absent.
    const BASELINE_BODY: &str = r#"{"forecastMonth":"2023-12","generatedAt":1700000000000,"model":"seat_what_if","price":null,"priceEffectiveForMonth":false,"seats":{"count":null,"observedAt":null},"sourceMonth":"2023-11","storage":{"coverage":"unavailable","observedAt":null,"originalBytes":null}}"#;
    const HOLDING_OK_BODY: &str = "{\"context\":{\"userId\":\"admin\"},\"data\":BASELINE}";
    const PLATFORM_OK_BODY: &str = "{\"context\":{\"assignmentId\":\"platform-assignment\",\"holdingId\":\"h003\",\"holdingSlug\":\"erpx\",\"platform\":true,\"role\":\"platform_admin\",\"userId\":\"operator\"},\"data\":BASELINE}";
    const PLATFORM_AUDITOR_OK_BODY: &str =
        "{\"context\":{\"platform\":true,\"role\":\"platform_auditor\"},\"data\":BASELINE}";

    fn ok_body(template: &str) -> String {
        template.replace("BASELINE", BASELINE_BODY)
    }

    fn assert_secured(response: &Response) {
        assert_eq!(response.headers()["content-type"], "application/json");
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }

    fn body_of(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = block_on(
            erpx_platform_runtime_server::public::http_support::body::to_bytes(
                response.into_body(),
                64 * 1024,
            ),
        )
        .unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn assert_error(response: Response, status: StatusCode, error: (&str, &str)) {
        assert_secured(&response);
        let (actual, body) = body_of(response);
        assert_eq!(actual, status);
        assert_eq!(body, exact_error(error.0, error.1));
    }

    fn assert_ok(response: Response, template: &str) {
        assert_secured(&response);
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, ok_body(template));
    }

    #[test]
    fn forecast_returns_the_complete_owner_payload() {
        let (state, fake) = state(baseline_value());
        assert_ok(
            block_on(state.forecast(&headers(Some("http://127.0.0.1:3102")), "acme", None)),
            HOLDING_OK_BODY,
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["holding.erpxbrowser.test:3102:acme:-"]
        );
    }

    #[test]
    fn rejects_foreign_origin_unknown_holding_and_query_exact() {
        let (router_state, fake) = state(baseline_value());
        let origin = Some("http://127.0.0.1:3102");

        assert_error(
            block_on(router_state.forecast(&headers(Some("https://evil.test")), "acme", None)),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert_error(
            block_on(router_state.forecast(&headers(Some("")), "acme", None)),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert_error(
            block_on(router_state.forecast(&headers(origin), "other", None)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        assert_error(
            block_on(router_state.forecast(&headers(origin), "acme", Some("month=2027-01"))),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn rejects_transport_edges_exact() {
        let (state, fake) = state(baseline_value());
        let origin = Some("http://127.0.0.1:3102");
        let invalid = StatusCode::UNPROCESSABLE_ENTITY;

        // House convention across the billing routers: absent Origin is
        // served, present Origin must be exact and unique.
        assert_ok(
            block_on(state.forecast(&headers(None), "acme", None)),
            HOLDING_OK_BODY,
        );

        let mut duplicate_origin = headers(origin);
        duplicate_origin.append("origin", "http://127.0.0.1:3102".parse().unwrap());
        assert_error(
            block_on(state.forecast(&duplicate_origin, "acme", None)),
            invalid,
            REQUEST_INVALID,
        );

        let mut duplicate_host = headers(origin);
        duplicate_host.append("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        assert_error(
            block_on(state.forecast(&duplicate_host, "acme", None)),
            invalid,
            REQUEST_INVALID,
        );

        let mut no_host = headers(origin);
        no_host.remove("host");
        assert_error(
            block_on(state.forecast(&no_host, "acme", None)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );

        let mut empty_host = headers(origin);
        empty_host.insert("host", "".parse().unwrap());
        assert_error(
            block_on(state.forecast(&empty_host, "acme", None)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        assert_eq!(fake.seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn platform_selection_carries_the_customer_and_the_canonical_envelope() {
        let (state, fake) = platform_state(json!({
            "userId": "operator", "holdingId": "h003", "holdingSlug": "erpx",
            "platform": true, "role": "platform_admin", "assignmentId": "platform-assignment"
        }));
        // The owner owns the envelope: exactly the canonical `{data, context}`
        // object, with the complete 8-field baseline and no projection.
        assert_ok(
            block_on(state.forecast(&platform_headers(), "erpx", Some("holdingId=h001"))),
            PLATFORM_OK_BODY,
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["erpx-internal.jesadakorn.com:erpx:h001"]
        );

        // The auditor role reaches the same customer forecast.
        let (state, fake) = platform_state(json!({"platform": true, "role": "platform_auditor"}));
        assert_ok(
            block_on(state.forecast(&platform_headers(), "erpx", Some("holdingId=h001"))),
            PLATFORM_AUDITOR_OK_BODY,
        );
        assert_eq!(fake.seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn platform_selection_fails_closed_for_reserved_holding_and_role() {
        let (state, fake) = platform_state(json!({
            "platform": true, "role": "platform_admin"
        }));
        assert_error(
            block_on(state.forecast(&platform_headers(), "erpx", Some("holdingId=h003"))),
            StatusCode::UNPROCESSABLE_ENTITY,
            HOLDING_REQUIRED,
        );
        assert_eq!(fake.seen.lock().unwrap().len(), 0);
        for query in [
            "holdingId=H001",
            "holdingId=",
            "holdingId=h001&month=2027-01",
            "month=2027-01",
            "holdingId=h001 ",
        ] {
            assert_error(
                block_on(state.forecast(&platform_headers(), "erpx", Some(query))),
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            );
        }
        assert_error(
            block_on(state.forecast(
                &platform_headers(),
                "erpx",
                Some(&format!("holdingId={}", "h".repeat(65))),
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert_eq!(fake.seen.lock().unwrap().len(), 0);

        // The platform surface without a selector serves the ERPX workspace
        // itself through the backend; only an explicit selector is bounded.
        assert_ok(
            block_on(state.forecast(&platform_headers(), "erpx", None)),
            "{\"context\":{\"platform\":true,\"role\":\"platform_admin\"},\"data\":BASELINE}",
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["erpx-internal.jesadakorn.com:erpx:-"]
        );

        for context in [
            json!({"platform": true, "role": "platform_support"}),
            json!({"platform": false, "role": "holding_owner"}),
            json!({"platform": true}),
            json!({"role": "platform_admin"}),
            json!({"platform": "true", "role": "platform_admin"}),
        ] {
            let (state, fake) = platform_state(context);
            assert_error(
                block_on(state.forecast(&platform_headers(), "erpx", Some("holdingId=h001"))),
                StatusCode::FORBIDDEN,
                PLATFORM_FORBIDDEN,
            );
            assert_eq!(fake.seen.lock().unwrap().len(), 1);
        }
    }

    #[test]
    fn rejects_a_customer_selector_outside_the_platform_surface() {
        let (state, fake) = state(baseline_value());
        assert_error(
            block_on(state.forecast(
                &headers(Some("http://127.0.0.1:3102")),
                "acme",
                Some("holdingId=h001"),
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert_eq!(fake.seen.lock().unwrap().len(), 0);
    }

    #[test]
    fn source_mismatch_is_unavailable_exact() {
        let origin = Some("http://127.0.0.1:3102");
        let unavailable = StatusCode::SERVICE_UNAVAILABLE;

        let mut partial = baseline_value();
        partial.as_object_mut().unwrap().remove("seats");
        let mut extra = baseline_value();
        extra
            .as_object_mut()
            .unwrap()
            .insert("extra".into(), json!(true));
        let mut wrong_model = baseline_value();
        wrong_model["model"] = json!("other_model");
        let mut bad_coverage = baseline_value();
        bad_coverage["storage"]["coverage"] = json!("complete");
        for data in [
            partial,
            extra,
            wrong_model,
            bad_coverage,
            json!(null),
            json!([]),
        ] {
            let (state, fake) = state(data);
            assert_error(
                block_on(state.forecast(&headers(origin), "acme", None)),
                unavailable,
                SOURCE_INVALID,
            );
            assert_eq!(fake.seen.lock().unwrap().len(), 1);
        }

        // A non-object context fails closed before the payload is projected.
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            data: baseline_value(),
            context: json!("admin"),
            error: None,
        });
        let state = BillingForecastHttpState::new(vec![BillingForecastHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake,
        }])
        .unwrap();
        assert_error(
            block_on(state.forecast(&headers(origin), "acme", None)),
            unavailable,
            SOURCE_INVALID,
        );
    }

    #[test]
    fn backend_error_propagates_exact() {
        fn failing_state(error: BusinessError) -> (BillingForecastHttpState, Arc<Fake>) {
            let fake = Arc::new(Fake {
                seen: Mutex::new(Vec::new()),
                data: baseline_value(),
                context: json!({"userId": "admin"}),
                error: Some(error),
            });
            let state = BillingForecastHttpState::new(vec![BillingForecastHttpTarget {
                host: "holding.erpxbrowser.test:3102".into(),
                holding_slug: "acme".into(),
                company_id: "acme-co".into(),
                origin: "http://127.0.0.1:3102".into(),
                backend: fake.clone(),
            }])
            .unwrap();
            (state, fake)
        }
        let origin = Some("http://127.0.0.1:3102");

        let (state, fake) = failing_state(BusinessError::new(
            FailureKind::Unavailable,
            "BILLING_FORECAST_BACKEND_UNAVAILABLE",
            "The native Billing forecast backend is unavailable.",
        ));
        assert_error(
            block_on(state.forecast(&headers(origin), "acme", None)),
            StatusCode::SERVICE_UNAVAILABLE,
            (
                "BILLING_FORECAST_BACKEND_UNAVAILABLE",
                "The native Billing forecast backend is unavailable.",
            ),
        );
        assert_eq!(fake.seen.lock().unwrap().len(), 1);

        let (state, _) = failing_state(BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in required.",
        ));
        assert_error(
            block_on(state.forecast(&headers(origin), "acme", None)),
            StatusCode::UNAUTHORIZED,
            ("UNAUTHENTICATED", "Sign in required."),
        );
    }

    #[test]
    fn configuration_errors_pin_exact_code_and_message() {
        fn target(host: &str, slug: &str, origin: &str) -> BillingForecastHttpTarget {
            BillingForecastHttpTarget {
                host: host.into(),
                holding_slug: slug.into(),
                company_id: "acme-co".into(),
                origin: origin.into(),
                backend: Arc::new(Fake {
                    seen: Mutex::new(Vec::new()),
                    data: baseline_value(),
                    context: json!({"userId": "admin"}),
                    error: None,
                }),
            }
        }
        const HOST: &str = "holding.erpxbrowser.test:3102";
        const ORIGIN: &str = "http://127.0.0.1:3102";
        let valid = || target(HOST, "acme", ORIGIN);
        let cases = vec![
            vec![valid(), valid()],
            vec![target("", "acme", ORIGIN)],
            vec![target(HOST, "", ORIGIN)],
            vec![target(HOST, &"a".repeat(129), ORIGIN)],
            vec![target(HOST, "Acme", ORIGIN)],
            vec![target(HOST, "acme/x", ORIGIN)],
            vec![target(HOST, "acme", "http://acme.example.test")],
            vec![target(HOST, "acme", "https://acme.example.test:443")],
            vec![target(HOST, "acme", "https://acme.example.test/path")],
            vec![target(HOST, "acme", "http://127.0.0.1")],
            vec![target(HOST, "acme", "http://127.0.0.1:123456")],
            vec![target(HOST, "acme", "https://")],
        ];
        for targets in cases {
            let error = billing_forecast_router(targets).unwrap_err();
            assert_eq!((error.code, error.message), CONFIGURATION_INVALID);
        }
        assert!(billing_forecast_router(vec![valid()]).is_ok());
        assert!(
            billing_forecast_router(vec![
                target(HOST, "acme", ORIGIN),
                target(
                    "erpx-internal.jesadakorn.com",
                    "erpx",
                    "https://erpx-internal.jesadakorn.com"
                ),
            ])
            .is_ok()
        );
    }

    const HOLDING_ROUTE: &str = "/api/v1/holdings/acme/billing/forecast";
    const PLATFORM_ROUTE: &str = "/api/v1/holdings/erpx/billing/forecast?holdingId=h001";
    const HOLDING_HOST: &str = "holding.erpxbrowser.test:3102";
    const HOLDING_ORIGIN: &str = "http://127.0.0.1:3102";
    const PLATFORM_HOST: &str = "erpx-internal.jesadakorn.com";
    const PLATFORM_ORIGIN: &str = "https://erpx-internal.jesadakorn.com";

    async fn serve_router(
        holding_fake: Arc<Fake>,
        platform_fake: Arc<Fake>,
    ) -> std::net::SocketAddr {
        let router = billing_forecast_router(vec![
            BillingForecastHttpTarget {
                host: HOLDING_HOST.into(),
                holding_slug: "acme".into(),
                company_id: "acme-co".into(),
                origin: HOLDING_ORIGIN.into(),
                backend: holding_fake,
            },
            BillingForecastHttpTarget {
                host: PLATFORM_HOST.into(),
                holding_slug: "erpx".into(),
                company_id: "acme-co".into(),
                origin: PLATFORM_ORIGIN.into(),
                backend: platform_fake,
            },
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_string();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        (status, head, body)
    }

    fn raw_get(path: &str, host: &str, origin: Option<&str>) -> String {
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: close\r\n\r\n")
    }

    #[tokio::test]
    async fn router_serves_both_surfaces_and_rejects_edges_exact() {
        let holding_fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            data: baseline_value(),
            context: json!({"userId": "admin"}),
            error: None,
        });
        let platform_fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            data: baseline_value(),
            context: json!({
                "userId": "operator", "holdingId": "h003", "holdingSlug": "erpx",
                "platform": true, "role": "platform_admin", "assignmentId": "platform-assignment"
            }),
            error: None,
        });
        let addr = serve_router(holding_fake.clone(), platform_fake.clone()).await;

        for (path, host, origin, expected) in [
            (
                HOLDING_ROUTE,
                HOLDING_HOST,
                Some(HOLDING_ORIGIN),
                ok_body(HOLDING_OK_BODY),
            ),
            (
                PLATFORM_ROUTE,
                PLATFORM_HOST,
                Some(PLATFORM_ORIGIN),
                ok_body(PLATFORM_OK_BODY),
            ),
        ] {
            let (status, head, text) = http_raw(addr, raw_get(path, host, origin)).await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(text, expected, "{path}");
            assert!(
                head.to_ascii_lowercase()
                    .contains("cache-control: private, no-store"),
                "{path}"
            );
            assert!(
                head.to_ascii_lowercase()
                    .contains("content-type: application/json"),
                "{path}"
            );
        }

        // Absent Origin is served; a present Origin must be exact and unique.
        let (status, _, text) = http_raw(addr, raw_get(HOLDING_ROUTE, HOLDING_HOST, None)).await;
        assert_eq!(status, 200);
        assert_eq!(text, ok_body(HOLDING_OK_BODY));

        let (status, _, text) = http_raw(
            addr,
            raw_get(HOLDING_ROUTE, HOLDING_HOST, Some("https://evil.test")),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));

        let duplicate_origin = format!(
            "GET {HOLDING_ROUTE} HTTP/1.1\r\nHost: {HOLDING_HOST}\r\nOrigin: {HOLDING_ORIGIN}\r\nOrigin: {HOLDING_ORIGIN}\r\nConnection: close\r\n\r\n"
        );
        let (status, _, text) = http_raw(addr, duplicate_origin).await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        // The URI query reaches the owner selector: a customer Holding
        // rejects any holdingId, the platform surface rejects h003.
        let (status, _, text) = http_raw(
            addr,
            raw_get(
                "/api/v1/holdings/acme/billing/forecast?holdingId=h001",
                HOLDING_HOST,
                Some(HOLDING_ORIGIN),
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        let (status, _, text) = http_raw(
            addr,
            raw_get(
                "/api/v1/holdings/erpx/billing/forecast?holdingId=h003",
                PLATFORM_HOST,
                Some(PLATFORM_ORIGIN),
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(HOLDING_REQUIRED.0, HOLDING_REQUIRED.1));

        let post = format!(
            "POST {HOLDING_ROUTE} HTTP/1.1\r\nHost: {HOLDING_HOST}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let (status, _, text) = http_raw(addr, post).await;
        assert_eq!(status, 405);
        assert_eq!(text, "");

        let (status, _, text) = http_raw(
            addr,
            raw_get(
                "/api/v1/holdings/acme/billing/unknown",
                HOLDING_HOST,
                Some(HOLDING_ORIGIN),
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, "");

        assert_eq!(
            holding_fake.seen.lock().unwrap().as_slice(),
            [
                "holding.erpxbrowser.test:3102:acme:-",
                "holding.erpxbrowser.test:3102:acme:-",
            ]
        );
        assert_eq!(
            platform_fake.seen.lock().unwrap().as_slice(),
            ["erpx-internal.jesadakorn.com:erpx:h001"]
        );
    }
}
