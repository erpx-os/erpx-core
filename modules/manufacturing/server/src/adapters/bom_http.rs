//! Owner-local HTTP ingress for the native Manufacturing BOM register read.
//!
//! Transport facts only: registered Host/Holding target, bounded private JSON
//! and business-error mapping. Normal Account session resolution, current
//! Company scope, purchase admission and the serializable owner read remain
//! composition responsibilities supplied through the backend trait.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type BomHttpFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BomHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub specification_id: Option<&'a str>,
}

#[derive(Clone, Debug)]
pub struct BomHttpResponse {
    /// Owner read data. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl BomHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope, purchase and owner-unit adapter.
/// The router never mints a session, actor, Company scope or purchase.
pub trait BomHttpBackend: Send + Sync {
    fn read<'a>(&'a self, request: BomHttpRequest<'a>) -> BomHttpFuture<'a, BomHttpResponse>;

    fn read_specification<'a>(
        &'a self,
        _request: BomHttpRequest<'a>,
        _specification_id: &'a str,
    ) -> BomHttpFuture<'a, Option<BomHttpResponse>> {
        Box::pin(async { Ok(None) })
    }
}

pub struct BomHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn BomHttpBackend>,
}

struct BomHttpState {
    targets: BTreeMap<(String, String), BomHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_REQUEST_INVALID",
        "Use one unambiguous Manufacturing bill of materials request.",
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

pub fn bom_router(targets: Vec<BomHttpTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "MANUFACTURING_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/manufacturing/specifications",
            get(read_register),
        )
        .with_state(Arc::new(BomHttpState {
            targets: configured,
        })))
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

fn target<'a>(
    state: &'a BomHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a BomHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn parse_specification_selector(query: Option<&str>) -> Result<Option<String>, BusinessError> {
    let Some(query) = query else {
        return Ok(None);
    };
    let mut selector: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            return Err(request_invalid());
        }
        let (key, value) = pair.split_once('=').ok_or_else(request_invalid)?;
        if key != "specification" || selector.is_some() || value.is_empty() {
            return Err(request_invalid());
        }
        if !crate::domain::bom::identifier(value) {
            return Err(request_invalid());
        }
        selector = Some(value.to_owned());
    }
    Ok(selector)
}

fn extract_specification(
    data: &serde_json::Value,
    id: &str,
) -> Result<serde_json::Value, BusinessError> {
    let found = data
        .get("specifications")
        .and_then(serde_json::Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("id").and_then(serde_json::Value::as_str) == Some(id))
        })
        .cloned()
        .ok_or_else(missing)?;
    Ok(serde_json::json!({"specifications": [found]}))
}

async fn read_register(
    State(state): State<Arc<BomHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let specification_id = parse_specification_selector(request.uri().query())?;
        let target = target(&state, request.headers(), &slug)?;
        if let Some(id) = specification_id.as_deref() {
            let reply = target
                .backend
                .read_specification(
                    BomHttpRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: request.headers(),
                        specification_id: Some(id),
                    },
                    id,
                )
                .await?;
            if let Some(reply) = reply {
                return Ok(reply);
            }
        }
        let mut reply = target
            .backend
            .read(BomHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: request.headers(),
                specification_id: specification_id.as_deref(),
            })
            .await?;
        if let Some(id) = specification_id.as_deref() {
            reply.data = extract_specification(&reply.data, id)?;
        }
        Ok::<_, BusinessError>(reply)
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serve;

    fn target(backend: Arc<dyn BomHttpBackend>) -> BomHttpTarget {
        BomHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    struct Fixed {
        fail: Option<BusinessError>,
    }

    impl BomHttpBackend for Fixed {
        fn read<'a>(&'a self, _: BomHttpRequest<'a>) -> BomHttpFuture<'a, BomHttpResponse> {
            Box::pin(async move {
                if let Some(error) = &self.fail {
                    return Err(BusinessError::new(error.kind, error.code, error.message));
                }
                Ok(BomHttpResponse {
                    data: serde_json::json!({"specifications": []}),
                    context: serde_json::json!({"userId": "user"}),
                })
            })
        }
    }

    fn fixed(fail: Option<BusinessError>) -> Arc<dyn BomHttpBackend> {
        Arc::new(Fixed { fail })
    }

    fn header_value(response: &Response, name: &str) -> Option<String> {
        response
            .headers()
            .get(name)
            .map(|value| value.to_str().unwrap().to_owned())
    }

    #[test]
    fn transport_failures_serialize_exact_ts_error_bytes() {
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
                "MANUFACTURING_REQUEST_INVALID",
                "Use one unambiguous Manufacturing bill of materials request.",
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
        let response = error_response(BusinessError::new(
            FailureKind::Unavailable,
            "MANUFACTURING_BOM_SOURCE_INVALID",
            "Reload the current BOM.",
        ));
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            header_value(&response, "content-type").as_deref(),
            Some("application/json")
        );
        // Sibling routers (planning/specification) add no-store headers on
        // success only; errors rely on the JSON content type alone.
        assert_eq!(header_value(&response, "cache-control"), None);
        assert_eq!(header_value(&response, "referrer-policy"), None);
        assert_eq!(header_value(&response, "x-content-type-options"), None);
    }

    #[test]
    fn success_value_and_bounded_headers_match_ts_client_contract() {
        let value = BomHttpResponse {
            data: serde_json::json!({"specifications": []}),
            context: serde_json::json!({"userId": "user"}),
        }
        .value();
        assert_eq!(
            serde_json::to_string(&value).unwrap(),
            serde_json::to_string(&serde_json::json!({
                "data": {"specifications": []},
                "context": {"userId": "user"},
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
    fn origin_validation_requires_exact_https_browser_origin() {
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
            "acme.example.test",
            "",
        ] {
            assert!(!valid_origin(invalid), "{invalid}");
        }
    }

    #[test]
    fn unique_header_rejects_duplicates_and_non_text_values() {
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
            Err((FailureKind::InvalidInput, "MANUFACTURING_REQUEST_INVALID"))
        );

        let mut binary = HeaderMap::new();
        binary.insert("host", HeaderValue::from_bytes(&[0xff]).unwrap());
        assert_eq!(
            outcome(&binary),
            Err((FailureKind::InvalidInput, "MANUFACTURING_REQUEST_INVALID"))
        );
    }

    #[test]
    fn router_configuration_errors_use_exact_code() {
        let backend = || fixed(None);
        for targets in [
            vec![BomHttpTarget {
                host: String::new(),
                ..target(backend())
            }],
            vec![BomHttpTarget {
                holding_slug: String::new(),
                ..target(backend())
            }],
            vec![BomHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target(backend())
            }],
            vec![target(backend()), target(backend())],
        ] {
            let error = bom_router(targets).unwrap_err();
            assert_eq!(
                (error.kind, error.code, error.message),
                (
                    FailureKind::InvalidInput,
                    "MANUFACTURING_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                )
            );
        }
        assert!(bom_router(vec![target(backend())]).is_ok());
        assert!(bom_router(Vec::new()).is_ok());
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
    async fn socket_parity_exact_status_body_and_headers() {
        let router = bom_router(vec![
            target(fixed(None)),
            BomHttpTarget {
                host: "fail.example.test".into(),
                holding_slug: "fail".into(),
                origin: "https://fail.example.test".into(),
                backend: fixed(Some(BusinessError::new(
                    FailureKind::Unavailable,
                    "MANUFACTURING_BOM_SOURCE_INVALID",
                    "Reload the current BOM.",
                ))),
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
        let path = "/api/v1/holdings/acme/manufacturing/specifications";

        let response = raw_http(addr, &get(path, "acme.example.test")).await;
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        assert!(
            response
                .to_ascii_lowercase()
                .contains("content-type: application/json"),
            "{response}"
        );
        assert_eq!(
            body_of(&response),
            serde_json::to_string(&serde_json::json!({
                "data": {"specifications": []},
                "context": {"userId": "user"},
            }))
            .unwrap()
        );

        let response = raw_http(addr, &get(&format!("{path}?view=all"), "acme.example.test")).await;
        assert!(response.starts_with("HTTP/1.1 422 "), "{response}");
        assert_eq!(
            body_of(&response),
            r#"{"error":{"code":"MANUFACTURING_REQUEST_INVALID","message":"Use one unambiguous Manufacturing bill of materials request."}}"#
        );

        let response = raw_http(
            addr,
            &get(
                "/api/v1/holdings/missing/manufacturing/specifications",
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
                "/api/v1/holdings/fail/manufacturing/specifications",
                "fail.example.test",
            ),
        )
        .await;
        assert!(response.starts_with("HTTP/1.1 503 "), "{response}");
        assert_eq!(
            body_of(&response),
            r#"{"error":{"code":"MANUFACTURING_BOM_SOURCE_INVALID","message":"Reload the current BOM."}}"#
        );

        // Duplicate Host is rejected before the backend runs.
        let response = raw_http(
            addr,
            &format!(
                "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(
            response.starts_with("HTTP/1.1 400")
                || body_of(&response).contains("MANUFACTURING_REQUEST_INVALID"),
            "{response}"
        );
        server.abort();
    }

    #[test]
    fn specification_selector_parses_exactly_one_bounded_id() {
        assert_eq!(parse_specification_selector(None).unwrap(), None);
        assert_eq!(
            parse_specification_selector(Some("specification=spec-1")).unwrap(),
            Some("spec-1".to_owned())
        );
        for query in [
            "view=all",
            "specification=",
            "specification=spec-1&specification=spec-2",
            "specification=spec-1&view=all",
            "specification=bad\u{0001}id",
            "",
        ] {
            assert!(
                parse_specification_selector(Some(query)).is_err(),
                "{query}"
            );
        }
        let overlong = format!("specification={}", "x".repeat(201));
        assert!(parse_specification_selector(Some(&overlong)).is_err());
    }

    #[test]
    fn specification_extraction_returns_the_full_record_or_not_found() {
        let data = serde_json::json!({
            "specifications": [
                {"id": "spec-1", "name": "One", "lines": [{"id": "line-1"}], "operations": []},
                {"id": "spec-2", "name": "Two", "lines": [], "operations": []}
            ]
        });
        let one = extract_specification(&data, "spec-1").unwrap();
        assert_eq!(one["specifications"].as_array().unwrap().len(), 1);
        assert_eq!(one["specifications"][0]["lines"][0]["id"], "line-1");
        let error = extract_specification(&data, "spec-9").unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "NOT_FOUND");
    }

    struct DetailProbe {
        list_calls: std::sync::Mutex<usize>,
        detail_seen: std::sync::Mutex<Vec<String>>,
    }

    impl BomHttpBackend for DetailProbe {
        fn read<'a>(&'a self, _request: BomHttpRequest<'a>) -> BomHttpFuture<'a, BomHttpResponse> {
            *self.list_calls.lock().unwrap() += 1;
            Box::pin(async {
                Ok(BomHttpResponse {
                    data: serde_json::json!({"specifications": [{"id": "spec-1", "name": "Bounded"}]}),
                    context: serde_json::json!({"userId": "user"}),
                })
            })
        }

        fn read_specification<'a>(
            &'a self,
            _request: BomHttpRequest<'a>,
            specification_id: &'a str,
        ) -> BomHttpFuture<'a, Option<BomHttpResponse>> {
            self.detail_seen
                .lock()
                .unwrap()
                .push(specification_id.to_owned());
            let specification_id = specification_id.to_owned();
            Box::pin(async move {
                match specification_id.as_str() {
                    "spec-9" => Ok(Some(BomHttpResponse {
                        data: serde_json::json!({"specifications": [{"id": "spec-9", "name": "BeyondBound", "lines": [{"id": "line-9"}]}]}),
                        context: serde_json::json!({"userId": "user"}),
                    })),
                    "denied" => Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "MANUFACTURING_BOM_PERMISSION_REQUIRED",
                        "Denied.",
                    )),
                    _ => Err(BusinessError::new(
                        FailureKind::NotFound,
                        "SPECIFICATION_NOT_FOUND",
                        "Not found.",
                    )),
                }
            })
        }
    }

    #[tokio::test]
    async fn specification_detail_fetches_by_id_and_preserves_denial_and_not_found() {
        let probe = Arc::new(DetailProbe {
            list_calls: std::sync::Mutex::new(0),
            detail_seen: std::sync::Mutex::new(Vec::new()),
        });
        let router = bom_router(vec![BomHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe.clone() as Arc<dyn BomHttpBackend>,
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
        let path = "/api/v1/holdings/acme/manufacturing/specifications";

        let response = raw_http(addr, &get(&format!("{path}?specification=spec-9"))).await;
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        assert!(body_of(&response).contains("BeyondBound"), "{response}");
        assert!(body_of(&response).contains("line-9"), "{response}");
        assert_eq!(*probe.list_calls.lock().unwrap(), 0);
        assert_eq!(
            probe.detail_seen.lock().unwrap().as_slice(),
            ["spec-9".to_owned()]
        );

        let response = raw_http(addr, &get(&format!("{path}?specification=missing"))).await;
        assert!(response.starts_with("HTTP/1.1 404 "), "{response}");
        assert!(
            body_of(&response).contains("SPECIFICATION_NOT_FOUND"),
            "{response}"
        );

        let response = raw_http(addr, &get(&format!("{path}?specification=denied"))).await;
        assert!(response.starts_with("HTTP/1.1 403 "), "{response}");
        assert_eq!(*probe.list_calls.lock().unwrap(), 0);

        let response = raw_http(addr, &get(path)).await;
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        assert_eq!(*probe.list_calls.lock().unwrap(), 1);
        server.abort();
    }
}
