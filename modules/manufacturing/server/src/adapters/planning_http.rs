//! Owner-local HTTP ingress for the native Planning workspace read.
//!
//! Transport facts only: a registered Host/Holding target, exact origin
//! validation, no query ambiguity and bounded JSON/error mapping. Normal
//! Account session resolution, the selected Company/branch scope, package
//! admission and the serializable owner read remain composition
//! responsibilities behind [`PlanningHttpBackend`].
use erpx_planning_server::public::planning::{identifier, source_invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type PlanningHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct PlanningHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub scenario_id: Option<&'a str>,
    pub recommendation_id: Option<&'a str>,
}

#[derive(Clone, Debug)]
pub struct PlanningHttpResponse {
    /// Owner workspace data. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl PlanningHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, permission or cross-owner label.
pub trait PlanningHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: PlanningHttpRequest<'a>,
    ) -> PlanningHttpFuture<'a, PlanningHttpResponse>;

    fn read_scenario<'a>(
        &'a self,
        _request: PlanningHttpRequest<'a>,
        _scenario_id: &'a str,
    ) -> PlanningHttpFuture<'a, Option<PlanningHttpResponse>> {
        Box::pin(async { Ok(None) })
    }

    fn read_recommendation<'a>(
        &'a self,
        _request: PlanningHttpRequest<'a>,
        _recommendation_id: &'a str,
    ) -> PlanningHttpFuture<'a, Option<PlanningHttpResponse>> {
        Box::pin(async { Ok(None) })
    }
}

pub struct PlanningHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn PlanningHttpBackend>,
}

pub struct PlanningHttpState {
    targets: BTreeMap<(String, String), PlanningHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub(crate) fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_REQUEST_INVALID",
        "Use one unambiguous Planning workspace request.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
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

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_data(value: &serde_json::Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == 5
            && object
                .get("scenarios")
                .is_some_and(serde_json::Value::is_array)
            && object
                .get("recommendations")
                .is_some_and(serde_json::Value::is_array)
            && object
                .get("resources")
                .is_some_and(serde_json::Value::is_array)
            && object
                .get("calendar")
                .is_some_and(serde_json::Value::is_array)
            && object
                .get("allocations")
                .is_some_and(serde_json::Value::is_array)
    })
}

fn parse_selectors(query: Option<&str>) -> Result<(Option<String>, Option<String>), BusinessError> {
    let Some(query) = query else {
        return Ok((None, None));
    };
    let mut scenario_id: Option<String> = None;
    let mut recommendation_id: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            return Err(request_invalid());
        }
        let (key, value) = pair.split_once('=').ok_or_else(request_invalid)?;
        let slot = match key {
            "scenario" => &mut scenario_id,
            "recommendation" => &mut recommendation_id,
            _ => return Err(request_invalid()),
        };
        if slot.is_some() || value.is_empty() || !identifier(value) {
            return Err(request_invalid());
        }
        *slot = Some(value.to_owned());
    }
    if scenario_id.is_some() && recommendation_id.is_some() {
        return Err(request_invalid());
    }
    Ok((scenario_id, recommendation_id))
}

fn row_id(row: &serde_json::Value) -> Option<&str> {
    row.get("id").and_then(serde_json::Value::as_str)
}

fn extract_scenario(
    data: &serde_json::Value,
    id: &str,
) -> Result<serde_json::Value, BusinessError> {
    let object = data.as_object().ok_or_else(missing)?;
    let scenario = object
        .get("scenarios")
        .and_then(serde_json::Value::as_array)
        .and_then(|rows| rows.iter().find(|row| row_id(row) == Some(id)))
        .cloned()
        .ok_or_else(missing)?;
    let mut selected = object.clone();
    selected.insert("scenarios".to_owned(), serde_json::json!([scenario]));
    for key in ["recommendations", "allocations"] {
        let kept: Vec<serde_json::Value> = object
            .get(key)
            .and_then(serde_json::Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter(|row| {
                        row.get("scenario_id").and_then(serde_json::Value::as_str) == Some(id)
                    })
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        selected.insert(key.to_owned(), serde_json::Value::Array(kept));
    }
    Ok(serde_json::Value::Object(selected))
}

fn extract_recommendation(
    data: &serde_json::Value,
    id: &str,
) -> Result<serde_json::Value, BusinessError> {
    let object = data.as_object().ok_or_else(missing)?;
    let recommendation = object
        .get("recommendations")
        .and_then(serde_json::Value::as_array)
        .and_then(|rows| rows.iter().find(|row| row_id(row) == Some(id)))
        .cloned()
        .ok_or_else(missing)?;
    let scenario_id = recommendation
        .get("scenario_id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let mut selected = object.clone();
    selected.insert(
        "recommendations".to_owned(),
        serde_json::json!([recommendation]),
    );
    let kept: Vec<serde_json::Value> = object
        .get("scenarios")
        .and_then(serde_json::Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter(|row| row_id(row) == Some(scenario_id.as_str()))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    selected.insert("scenarios".to_owned(), serde_json::Value::Array(kept));
    Ok(serde_json::Value::Object(selected))
}

impl PlanningHttpState {
    pub fn new(targets: Vec<PlanningHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || !valid_slug(&target.holding_slug)
                || !valid_origin(&target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(configuration_invalid());
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn read(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self.read_inner(headers, holding_slug, query).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn read_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Result<serde_json::Value, BusinessError> {
        let (scenario_id, recommendation_id) = parse_selectors(query)?;
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let detail = match (scenario_id.as_deref(), recommendation_id.as_deref()) {
            (Some(id), None) => {
                target
                    .backend
                    .read_scenario(
                        PlanningHttpRequest {
                            host: &target.host,
                            holding_slug: &target.holding_slug,
                            headers,
                            scenario_id: Some(id),
                            recommendation_id: None,
                        },
                        id,
                    )
                    .await?
            }
            (None, Some(id)) => {
                target
                    .backend
                    .read_recommendation(
                        PlanningHttpRequest {
                            host: &target.host,
                            holding_slug: &target.holding_slug,
                            headers,
                            scenario_id: None,
                            recommendation_id: Some(id),
                        },
                        id,
                    )
                    .await?
            }
            _ => None,
        };
        if let Some(response) = detail {
            if !valid_data(&response.data) || !response.context.is_object() {
                return Err(source_invalid());
            }
            return Ok(response.value());
        }
        let mut response = target
            .backend
            .read(PlanningHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers,
                scenario_id: scenario_id.as_deref(),
                recommendation_id: recommendation_id.as_deref(),
            })
            .await?;
        if !valid_data(&response.data) || !response.context.is_object() {
            return Err(source_invalid());
        }
        if let Some(id) = scenario_id.as_deref() {
            response.data = extract_scenario(&response.data, id)?;
        } else if let Some(id) = recommendation_id.as_deref() {
            response.data = extract_recommendation(&response.data, id)?;
        }
        Ok(response.value())
    }
}

pub fn planning_router(targets: Vec<PlanningHttpTarget>) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/planning/workspace",
            get(read_workspace),
        )
        .with_state(Arc::new(PlanningHttpState::new(targets)?)))
}

async fn read_workspace(
    State(state): State<Arc<PlanningHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    state
        .read(request.headers(), &slug, request.uri().query())
        .await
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

fn bounded(value: serde_json::Value) -> Response {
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

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    fn valid_data_value() -> serde_json::Value {
        serde_json::json!({
            "scenarios": [],
            "recommendations": [],
            "resources": [],
            "calendar": [],
            "allocations": []
        })
    }

    fn target(backend: Arc<dyn PlanningHttpBackend>) -> PlanningHttpTarget {
        PlanningHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    struct Fixed {
        fail: Option<BusinessError>,
        seen: Arc<Mutex<Vec<String>>>,
        data: serde_json::Value,
        context: serde_json::Value,
    }

    impl Fixed {
        fn ok() -> Arc<dyn PlanningHttpBackend> {
            Arc::new(Self {
                fail: None,
                seen: Arc::new(Mutex::new(Vec::new())),
                data: valid_data_value(),
                context: serde_json::json!({"userId": "planner"}),
            })
        }

        fn failing(error: BusinessError) -> Arc<dyn PlanningHttpBackend> {
            Arc::new(Self {
                fail: Some(error),
                seen: Arc::new(Mutex::new(Vec::new())),
                data: valid_data_value(),
                context: serde_json::json!({"userId": "planner"}),
            })
        }

        fn with(
            seen: Arc<Mutex<Vec<String>>>,
            data: serde_json::Value,
            context: serde_json::Value,
        ) -> Arc<dyn PlanningHttpBackend> {
            Arc::new(Self {
                fail: None,
                seen,
                data,
                context,
            })
        }
    }

    impl PlanningHttpBackend for Fixed {
        fn read<'a>(
            &'a self,
            request: PlanningHttpRequest<'a>,
        ) -> PlanningHttpFuture<'a, PlanningHttpResponse> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("{}|{}", request.host, request.holding_slug));
            Box::pin(async move {
                if let Some(error) = &self.fail {
                    return Err(BusinessError::new(error.kind, error.code, error.message));
                }
                Ok(PlanningHttpResponse {
                    data: self.data.clone(),
                    context: self.context.clone(),
                })
            })
        }
    }

    fn header_value(response: &Response, name: &str) -> Option<String> {
        response
            .headers()
            .get(name)
            .map(|value| value.to_str().unwrap().to_owned())
    }

    #[test]
    fn planning_transport_failures_serialize_exact_ts_error_bytes() {
        let not_found = missing();
        assert_eq!(
            (not_found.kind, not_found.code, not_found.message),
            (FailureKind::NotFound, "NOT_FOUND", "Not found.")
        );
        let invalid = request_invalid();
        assert_eq!(
            (invalid.kind, invalid.code, invalid.message),
            (
                FailureKind::InvalidInput,
                "PLANNING_REQUEST_INVALID",
                "Use one unambiguous Planning workspace request.",
            )
        );
        let source = source_invalid();
        assert_eq!(
            (source.kind, source.code, source.message),
            (
                FailureKind::Unavailable,
                "PLANNING_SOURCE_INVALID",
                "The current planning workspace source is invalid.",
            )
        );
        for (kind, expected_status) in [
            (FailureKind::InvalidInput, StatusCode::UNPROCESSABLE_ENTITY),
            (FailureKind::Unauthenticated, StatusCode::UNAUTHORIZED),
            (FailureKind::Forbidden, StatusCode::FORBIDDEN),
            (FailureKind::NotFound, StatusCode::NOT_FOUND),
            (FailureKind::Conflict, StatusCode::CONFLICT),
            (FailureKind::Unavailable, StatusCode::SERVICE_UNAVAILABLE),
        ] {
            assert_eq!(status(kind), expected_status);
        }
        let response = error_response(source_invalid());
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            header_value(&response, "content-type").as_deref(),
            Some("application/json")
        );
        // Success-only no-store headers: errors carry the JSON type alone,
        // matching the retained TS errorResponse pass-through bytes.
        assert_eq!(header_value(&response, "cache-control"), None);
        assert_eq!(header_value(&response, "referrer-policy"), None);
        assert_eq!(header_value(&response, "x-content-type-options"), None);
    }

    #[test]
    fn planning_success_value_and_bounded_headers_match_ts_client_contract() {
        let value = PlanningHttpResponse {
            data: valid_data_value(),
            context: serde_json::json!({"userId": "planner"}),
        }
        .value();
        assert_eq!(
            serde_json::to_string(&value).unwrap(),
            serde_json::to_string(&serde_json::json!({
                "data": valid_data_value(),
                "context": {"userId": "planner"},
            }))
            .unwrap()
        );
        let response = bounded(value);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_value(&response, "content-type").as_deref(),
            Some("application/json")
        );
        assert_eq!(
            header_value(&response, "cache-control").as_deref(),
            Some("private, no-store")
        );
        assert_eq!(
            header_value(&response, "referrer-policy").as_deref(),
            Some("no-referrer")
        );
        assert_eq!(
            header_value(&response, "x-content-type-options").as_deref(),
            Some("nosniff")
        );
    }

    #[test]
    fn planning_origin_validation_requires_exact_https_browser_origin() {
        for valid in [
            "https://acme.example.test",
            "https://acme.example.test:8443",
            "https://acme.example.test:1",
            "https://acme.example.test:65535",
        ] {
            assert!(valid_origin(valid), "{valid}");
        }
        for invalid in [
            "http://acme.example.test",
            "HTTPS://acme.example.test",
            "https://",
            "https://:8443",
            "https://acme.example.test/",
            "https://acme.example.test?view=all",
            "https://acme.example.test#frag",
            "https://user@acme.example.test",
            "https://acme.example.test:0",
            "https://acme.example.test:65536",
            "https://acme.example.test:abc",
            "https://acme.example.test:443:8443",
            "https://acme.example.test:",
            "acme.example.test",
            "",
        ] {
            assert!(!valid_origin(invalid), "{invalid}");
        }
    }

    #[test]
    fn planning_slug_validation_requires_bounded_lowercase_holding_slug() {
        for valid in ["acme", "a", "acme-1_prod", &"a".repeat(128)] {
            assert!(valid_slug(valid), "{valid}");
        }
        for invalid in [
            "",
            "Bad Slug",
            "ACME",
            "acme.test",
            "acme/test",
            &"a".repeat(129),
        ] {
            assert!(!valid_slug(invalid), "{invalid}");
        }
    }

    #[test]
    fn planning_unique_header_rejects_duplicates_and_non_text_values() {
        fn outcome(headers: &HeaderMap) -> Result<Option<String>, (FailureKind, &'static str)> {
            unique_header(headers, "host")
                .map(|value| value.map(str::to_owned))
                .map_err(|error| (error.kind, error.code))
        }
        assert_eq!(outcome(&HeaderMap::new()).unwrap(), None);

        let mut single = HeaderMap::new();
        single.insert("host", HeaderValue::from_static("acme.example.test"));
        assert_eq!(
            outcome(&single).unwrap(),
            Some("acme.example.test".to_owned())
        );

        let mut duplicate = HeaderMap::new();
        duplicate.append("host", HeaderValue::from_static("acme.example.test"));
        duplicate.append("host", HeaderValue::from_static("acme.example.test"));
        assert_eq!(
            outcome(&duplicate),
            Err((FailureKind::InvalidInput, "PLANNING_REQUEST_INVALID"))
        );

        let mut binary = HeaderMap::new();
        binary.insert("host", HeaderValue::from_bytes(&[0xff]).unwrap());
        assert_eq!(
            outcome(&binary),
            Err((FailureKind::InvalidInput, "PLANNING_REQUEST_INVALID"))
        );
    }

    #[test]
    fn planning_router_configuration_errors_use_exact_code() {
        for targets in [
            vec![PlanningHttpTarget {
                host: String::new(),
                ..target(Fixed::ok())
            }],
            vec![PlanningHttpTarget {
                holding_slug: "Bad Slug".into(),
                ..target(Fixed::ok())
            }],
            vec![PlanningHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target(Fixed::ok())
            }],
            vec![target(Fixed::ok()), target(Fixed::ok())],
        ] {
            let error = planning_router(targets).unwrap_err();
            assert_eq!(
                (error.kind, error.code, error.message),
                (
                    FailureKind::InvalidInput,
                    "PLANNING_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                )
            );
        }
        assert!(planning_router(vec![target(Fixed::ok())]).is_ok());
        assert!(planning_router(Vec::new()).is_ok());
    }

    #[test]
    fn planning_valid_data_requires_exact_five_workspace_arrays() {
        assert!(valid_data(&valid_data_value()));
        for invalid in [
            serde_json::json!({"scenarios": []}),
            serde_json::json!({
                "scenarios": [], "recommendations": [], "resources": [],
                "calendar": [], "allocations": [], "extra": []
            }),
            serde_json::json!({
                "scenarios": {}, "recommendations": [], "resources": [],
                "calendar": [], "allocations": []
            }),
            serde_json::json!([]),
            serde_json::Value::Null,
        ] {
            assert!(!valid_data(&invalid), "{invalid}");
        }
    }

    async fn raw_http(addr: std::net::SocketAddr, raw: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        String::from_utf8_lossy(&bytes).to_string()
    }

    fn body_of(response: &str) -> &str {
        response.split("\r\n\r\n").nth(1).unwrap_or("")
    }

    #[tokio::test]
    async fn planning_socket_parity_exact_status_body_and_headers() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = planning_router(vec![
            PlanningHttpTarget {
                backend: Fixed::with(
                    seen.clone(),
                    valid_data_value(),
                    serde_json::json!({"userId": "planner"}),
                ),
                ..target(Fixed::ok())
            },
            PlanningHttpTarget {
                host: "fail.example.test".into(),
                holding_slug: "fail".into(),
                origin: "https://fail.example.test".into(),
                backend: Fixed::failing(BusinessError::new(
                    FailureKind::Conflict,
                    "PLANNING_WORKSPACE_SOURCE_CHANGED",
                    "Synthetic changed planning source.",
                )),
            },
            PlanningHttpTarget {
                host: "bad.example.test".into(),
                holding_slug: "bad".into(),
                origin: "https://bad.example.test".into(),
                backend: Fixed::with(
                    seen.clone(),
                    serde_json::json!({"scenarios": []}),
                    serde_json::json!({"userId": "planner"}),
                ),
            },
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let get = |path: &str, host: &str| {
            format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
        };
        let path = "/api/v1/holdings/acme/planning/workspace";

        let response = raw_http(addr, &get(path, "acme.example.test")).await;
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        let lowered = response.to_ascii_lowercase();
        assert!(
            lowered.contains("content-type: application/json"),
            "{response}"
        );
        assert!(
            lowered.contains("cache-control: private, no-store"),
            "{response}"
        );
        assert!(
            lowered.contains("referrer-policy: no-referrer"),
            "{response}"
        );
        assert!(
            lowered.contains("x-content-type-options: nosniff"),
            "{response}"
        );
        assert_eq!(
            body_of(&response),
            serde_json::to_string(&serde_json::json!({
                "data": valid_data_value(),
                "context": {"userId": "planner"},
            }))
            .unwrap()
        );

        let response = raw_http(addr, &get(&format!("{path}?view=all"), "acme.example.test")).await;
        assert!(response.starts_with("HTTP/1.1 422 "), "{response}");
        assert_eq!(
            body_of(&response),
            r#"{"error":{"code":"PLANNING_REQUEST_INVALID","message":"Use one unambiguous Planning workspace request."}}"#
        );

        let response = raw_http(
            addr,
            &get(
                "/api/v1/holdings/missing/planning/workspace",
                "acme.example.test",
            ),
        )
        .await;
        assert!(response.starts_with("HTTP/1.1 404 "), "{response}");
        assert_eq!(
            body_of(&response),
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );

        let response = raw_http(
            addr,
            &get(
                "/api/v1/holdings/fail/planning/workspace",
                "fail.example.test",
            ),
        )
        .await;
        assert!(response.starts_with("HTTP/1.1 409 "), "{response}");
        assert_eq!(
            body_of(&response),
            r#"{"error":{"code":"PLANNING_WORKSPACE_SOURCE_CHANGED","message":"Synthetic changed planning source."}}"#
        );

        // Envelope-invalid backend data surfaces the exact source error.
        let response = raw_http(
            addr,
            &get(
                "/api/v1/holdings/bad/planning/workspace",
                "bad.example.test",
            ),
        )
        .await;
        assert!(response.starts_with("HTTP/1.1 503 "), "{response}");
        assert_eq!(
            body_of(&response),
            r#"{"error":{"code":"PLANNING_SOURCE_INVALID","message":"The current planning workspace source is invalid."}}"#
        );

        // Duplicate Host is rejected before the backend runs.
        let seen_before = seen.lock().unwrap().len();
        let response = raw_http(
            addr,
            &format!(
                "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(
            response.starts_with("HTTP/1.1 400")
                || body_of(&response).contains("PLANNING_REQUEST_INVALID"),
            "{response}"
        );
        assert_eq!(seen.lock().unwrap().len(), seen_before);
        server.abort();
    }

    #[test]
    fn planning_selectors_parse_exactly_one_bounded_id() {
        assert_eq!(parse_selectors(None).unwrap(), (None, None));
        assert_eq!(
            parse_selectors(Some("scenario=scenario-1")).unwrap(),
            (Some("scenario-1".to_owned()), None)
        );
        assert_eq!(
            parse_selectors(Some("recommendation=rec-1")).unwrap(),
            (None, Some("rec-1".to_owned()))
        );
        for query in [
            "scenario=",
            "scenario=scenario-1&scenario=scenario-2",
            "scenario=scenario-1&recommendation=rec-1",
            "view=all",
            "scenario=bad\u{0001}id",
            "",
        ] {
            assert!(parse_selectors(Some(query)).is_err(), "{query}");
        }
        let overlong = format!("recommendation={}", "x".repeat(201));
        assert!(parse_selectors(Some(&overlong)).is_err());
    }

    #[test]
    fn planning_extraction_returns_full_records_or_not_found() {
        let data = serde_json::json!({
            "scenarios": [
                {"id": "scenario-1", "shortages": [{"product_id": "p"}], "context": {}},
                {"id": "scenario-2", "shortages": [], "context": {}}
            ],
            "recommendations": [
                {"id": "rec-1", "scenario_id": "scenario-1"},
                {"id": "rec-2", "scenario_id": "scenario-2"}
            ],
            "resources": [],
            "calendar": [],
            "allocations": [
                {"id": "alloc-1", "scenario_id": "scenario-1"},
                {"id": "alloc-2", "scenario_id": "scenario-2"}
            ]
        });
        let scenario = extract_scenario(&data, "scenario-1").unwrap();
        assert_eq!(scenario["scenarios"].as_array().unwrap().len(), 1);
        assert_eq!(scenario["scenarios"][0]["shortages"][0]["product_id"], "p");
        assert_eq!(scenario["recommendations"].as_array().unwrap().len(), 1);
        assert_eq!(scenario["recommendations"][0]["id"], "rec-1");
        assert_eq!(scenario["allocations"].as_array().unwrap().len(), 1);
        assert_eq!(
            extract_scenario(&data, "scenario-9").unwrap_err().kind,
            FailureKind::NotFound
        );
        let recommendation = extract_recommendation(&data, "rec-2").unwrap();
        assert_eq!(recommendation["recommendations"][0]["id"], "rec-2");
        assert_eq!(recommendation["scenarios"].as_array().unwrap().len(), 1);
        assert_eq!(recommendation["scenarios"][0]["id"], "scenario-2");
        assert_eq!(
            extract_recommendation(&data, "rec-9").unwrap_err().code,
            "NOT_FOUND"
        );
    }

    struct DetailProbe {
        list_calls: std::sync::Mutex<usize>,
        scenario_seen: std::sync::Mutex<Vec<String>>,
        recommendation_seen: std::sync::Mutex<Vec<String>>,
    }

    impl PlanningHttpBackend for DetailProbe {
        fn read<'a>(
            &'a self,
            _request: PlanningHttpRequest<'a>,
        ) -> PlanningHttpFuture<'a, PlanningHttpResponse> {
            *self.list_calls.lock().unwrap() += 1;
            Box::pin(async {
                Ok(PlanningHttpResponse {
                    data: valid_data_value(),
                    context: serde_json::json!({"userId": "planner"}),
                })
            })
        }

        fn read_scenario<'a>(
            &'a self,
            _request: PlanningHttpRequest<'a>,
            scenario_id: &'a str,
        ) -> PlanningHttpFuture<'a, Option<PlanningHttpResponse>> {
            self.scenario_seen
                .lock()
                .unwrap()
                .push(scenario_id.to_owned());
            let scenario_id = scenario_id.to_owned();
            Box::pin(async move {
                match scenario_id.as_str() {
                    "scenario-9" => Ok(Some(PlanningHttpResponse {
                        data: serde_json::json!({
                            "scenarios": [{"id": "scenario-9", "shortages": [{"product_id": "p", "shortage_milli": 7}]}],
                            "recommendations": [],
                            "resources": [],
                            "calendar": [],
                            "allocations": []
                        }),
                        context: serde_json::json!({"userId": "planner"}),
                    })),
                    "denied" => Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLANNING_PERMISSION_REQUIRED",
                        "Denied.",
                    )),
                    _ => Err(BusinessError::new(
                        FailureKind::NotFound,
                        "PLANNING_SCENARIO_NOT_FOUND",
                        "Not found.",
                    )),
                }
            })
        }

        fn read_recommendation<'a>(
            &'a self,
            _request: PlanningHttpRequest<'a>,
            recommendation_id: &'a str,
        ) -> PlanningHttpFuture<'a, Option<PlanningHttpResponse>> {
            self.recommendation_seen
                .lock()
                .unwrap()
                .push(recommendation_id.to_owned());
            let recommendation_id = recommendation_id.to_owned();
            Box::pin(async move {
                match recommendation_id.as_str() {
                    "rec-9" => Ok(Some(PlanningHttpResponse {
                        data: serde_json::json!({
                            "scenarios": [{"id": "scenario-9"}],
                            "recommendations": [{"id": "rec-9", "scenario_id": "scenario-9"}],
                            "resources": [],
                            "calendar": [],
                            "allocations": []
                        }),
                        context: serde_json::json!({"userId": "planner"}),
                    })),
                    _ => Err(BusinessError::new(
                        FailureKind::NotFound,
                        "PLANNING_RECOMMENDATION_NOT_FOUND",
                        "Not found.",
                    )),
                }
            })
        }
    }

    #[tokio::test]
    async fn workspace_detail_fetches_by_id_and_preserves_denial_and_not_found() {
        use erpx_platform_runtime_server::public::http_support::serve;
        let probe = Arc::new(DetailProbe {
            list_calls: std::sync::Mutex::new(0),
            scenario_seen: std::sync::Mutex::new(Vec::new()),
            recommendation_seen: std::sync::Mutex::new(Vec::new()),
        });
        let router = planning_router(vec![PlanningHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe.clone() as Arc<dyn PlanningHttpBackend>,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let get = |path: &str| {
            format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n")
        };
        let path = "/api/v1/holdings/acme/planning/workspace";

        let response = raw_http(addr, &get(&format!("{path}?scenario=scenario-9"))).await;
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        assert!(body_of(&response).contains("scenario-9"), "{response}");
        assert_eq!(*probe.list_calls.lock().unwrap(), 0);
        assert_eq!(
            probe.scenario_seen.lock().unwrap().as_slice(),
            ["scenario-9".to_owned()]
        );

        let response = raw_http(addr, &get(&format!("{path}?recommendation=rec-9"))).await;
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        assert!(body_of(&response).contains("rec-9"), "{response}");
        assert_eq!(
            probe.recommendation_seen.lock().unwrap().as_slice(),
            ["rec-9".to_owned()]
        );

        let response = raw_http(addr, &get(&format!("{path}?scenario=missing"))).await;
        assert!(response.starts_with("HTTP/1.1 404 "), "{response}");
        assert!(
            body_of(&response).contains("PLANNING_SCENARIO_NOT_FOUND"),
            "{response}"
        );

        let response = raw_http(addr, &get(&format!("{path}?scenario=denied"))).await;
        assert!(response.starts_with("HTTP/1.1 403 "), "{response}");
        assert_eq!(*probe.list_calls.lock().unwrap(), 0);
        server.abort();
    }
}
