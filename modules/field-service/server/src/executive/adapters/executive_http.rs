//! Native Field executive axum ingress (owner-local port).
//!
//! Exact path (composition mounts the router; retained routes are not
//! deleted by this crate):
//! - `GET /api/v1/holdings/{holding_slug}/field-service/executive`
//!
//! Transport facts only: exact registered Host/Holding pair, exact browser
//! Origin when present, the closed registered query keys (parsed and
//! domain-validated in [`crate::executive::application::executive_http`]), empty body,
//! and error mapping — mirroring `workspace_detail_http`. The backend is the
//! composition port: it resolves the Account session/current Company scope
//! and executes the existing owner Postgres candidates
//! (`read_field_executive_candidates` / `read_field_evidence_candidates` in
//! [`crate::executive::adapters::executive`]) on a serializable unit under the current
//! Records/IAM witnesses. No SQL, scope selector or label authority is
//! accepted from the wire beyond the registered query. Returned payload
//! keeps the retained `{context,data}` envelope pinned by the domain witness.
use crate::executive::application::executive_http::{parse_query, project};
use crate::executive::domain::executive::FieldExecutiveQuery;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type FieldExecutiveFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FieldExecutiveRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub holding_id: &'a str,
    pub query: &'a FieldExecutiveQuery,
    pub headers: &'a HeaderMap,
}

/// Composition executes the owner Postgres executive read above and returns
/// the exact `{context,data}` payload the retained route returned.
pub trait FieldExecutiveBackend: Send + Sync {
    fn executive<'a>(
        &'a self,
        request: FieldExecutiveRequest<'a>,
    ) -> FieldExecutiveFuture<'a, Value>;
}

pub struct FieldExecutiveTarget {
    pub host: String,
    pub holding_slug: String,
    pub holding_id: String,
    pub origin: String,
    pub backend: Arc<dyn FieldExecutiveBackend>,
}

pub struct FieldExecutiveState {
    targets: BTreeMap<(String, String), FieldExecutiveTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "FIELD_SERVICE_EXECUTIVE_INVALID",
        "Use one bounded Field executive read.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FIELD_SERVICE_EXECUTIVE_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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
fn bounded(value: Value) -> Response {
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

impl FieldExecutiveState {
    pub fn new(targets: Vec<FieldExecutiveTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || !valid_slug(&target.holding_slug)
                || target.holding_id.is_empty()
                || target.holding_id.chars().count() > 200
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

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        slug: &str,
    ) -> Result<&'a FieldExecutiveTarget, BusinessError> {
        let host = unique_header(headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), slug.to_owned()))
            .ok_or_else(missing)?;
        if unique_header(headers, header::ORIGIN)?.is_some_and(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        Ok(target)
    }

    /// Socket-free dispatch used by the axum handler and parity tests.
    pub async fn executive(
        &self,
        headers: &HeaderMap,
        slug: &str,
        raw_query: Option<&str>,
    ) -> Response {
        match self.executive_inner(headers, slug, raw_query).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }
    async fn executive_inner(
        &self,
        headers: &HeaderMap,
        slug: &str,
        raw_query: Option<&str>,
    ) -> Result<Value, BusinessError> {
        // Predecessor order (composition `read_executive`): exact Host/Holding
        // target and browser Origin resolve before the registered query, so
        // a bad query with an unknown target is 404 and with a wrong Origin
        // is 403, not 422.
        let target = self.target(headers, slug)?;
        let query = parse_query(raw_query)?;
        let value = target
            .backend
            .executive(FieldExecutiveRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                holding_id: &target.holding_id,
                query: &query,
                headers,
            })
            .await?;
        project(value, &query)
    }
}

/// Build the exact Holding-target executive router. Every target must be a
/// distinct registered host/slug pair with a valid browser Origin and a
/// non-empty Holding identifier.
pub fn field_executive_router(targets: Vec<FieldExecutiveTarget>) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/executive",
            get(read_executive),
        )
        .with_state(Arc::new(FieldExecutiveState::new(targets)?)))
}

async fn read_executive(
    State(state): State<Arc<FieldExecutiveState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let raw_query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    if to_bytes(request.into_body(), 0).await.is_err() {
        return error_response(malformed());
    }
    state.executive(&headers, &slug, raw_query.as_deref()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_and_slug_admission_is_closed() {
        assert!(valid_origin("https://acme.jesadakorn.com"));
        assert!(!valid_origin("http://acme.jesadakorn.com"));
        assert!(!valid_origin("https://acme.jesadakorn.com/path"));
        assert!(valid_slug("acme"));
        assert!(!valid_slug("Acme"));
    }

    struct Noop;
    impl FieldExecutiveBackend for Noop {
        fn executive<'a>(
            &'a self,
            _: FieldExecutiveRequest<'a>,
        ) -> FieldExecutiveFuture<'a, Value> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ))
            })
        }
    }

    #[test]
    fn configured_targets_must_be_distinct() {
        let target = || FieldExecutiveTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            holding_id: "holding".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Noop),
        };
        assert!(FieldExecutiveState::new(vec![target()]).is_ok());
        assert!(FieldExecutiveState::new(vec![target(), target()]).is_err());
        let mut bad = target();
        bad.origin = "http://acme.jesadakorn.com".into();
        assert!(FieldExecutiveState::new(vec![bad]).is_err());
    }

    #[test]
    fn configuration_error_exact_code() {
        let target = FieldExecutiveTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            holding_id: "h1".into(),
            origin: "http://acme.jesadakorn.com".into(),
            backend: Arc::new(Noop),
        };
        let error = field_executive_router(vec![target]).unwrap_err();
        assert_eq!(error.code, "FIELD_SERVICE_EXECUTIVE_CONFIG_INVALID");
        assert_eq!(
            error.message,
            "Use exact distinct registered Holding targets."
        );
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    struct Fake {
        value: Value,
    }
    impl FieldExecutiveBackend for Fake {
        fn executive<'a>(
            &'a self,
            _: FieldExecutiveRequest<'a>,
        ) -> FieldExecutiveFuture<'a, Value> {
            let value = self.value.clone();
            Box::pin(async move { Ok(value) })
        }
    }

    struct FailFake;
    impl FieldExecutiveBackend for FailFake {
        fn executive<'a>(
            &'a self,
            _: FieldExecutiveRequest<'a>,
        ) -> FieldExecutiveFuture<'a, Value> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "BACKEND_DENIED",
                    "Backend denied.",
                ))
            })
        }
    }

    fn state_with(backend: Arc<dyn FieldExecutiveBackend>) -> FieldExecutiveState {
        FieldExecutiveState::new(vec![FieldExecutiveTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            holding_id: "h1".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend,
        }])
        .unwrap()
    }
    fn good_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "acme.jesadakorn.com".parse().unwrap());
        headers.insert(
            header::ORIGIN,
            "https://acme.jesadakorn.com".parse().unwrap(),
        );
        headers
    }
    fn wrong_origin_headers() -> HeaderMap {
        let mut headers = good_headers();
        headers.insert(header::ORIGIN, "https://other.example.com".parse().unwrap());
        headers
    }
    async fn status_and_body(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }
    const AGGREGATE: &str = "metric=open-service-orders&fromAt=0&toAt=86400000";
    const NOT_FOUND_BODY: &str = "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}";
    const MALFORMED_BODY: &str = "{\"error\":{\"code\":\"FIELD_SERVICE_EXECUTIVE_INVALID\",\"message\":\"Use one bounded Field executive read.\"}}";
    const ORIGIN_BODY: &str =
        "{\"error\":{\"code\":\"ORIGIN_FORBIDDEN\",\"message\":\"Use the application origin.\"}}";
    const QUERY_BODY: &str = "{\"error\":{\"code\":\"INVALID_FIELD_REPORT_QUERY\",\"message\":\"Use a registered Field report and date interval.\"}}";
    const SOURCE_BODY: &str = "{\"error\":{\"code\":\"FIELD_REPORT_SOURCE_INVALID\",\"message\":\"The current Field report is unavailable.\"}}";

    #[tokio::test]
    async fn success_exact_bytes_and_cache_headers() {
        // Aggregate read: `{context,data}` with `data.raw`/`data.sources`.
        let aggregate = serde_json::json!({"context":{"userId":"u1"},"data":{"raw":[{"label":"Open","value":"1"}],"sources":[]}});
        let state = state_with(Arc::new(Fake {
            value: aggregate.clone(),
        }));
        let response = state
            .executive(&good_headers(), "acme", Some(AGGREGATE))
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            response.headers().get(header::REFERRER_POLICY).unwrap(),
            "no-referrer"
        );
        assert_eq!(
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .unwrap(),
            "nosniff"
        );
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/json"
        );
        let (_, body) = status_and_body(response).await;
        assert_eq!(body, serde_json::to_string(&aggregate).unwrap());

        // Access probe (retained `accessOnly` read in metrics.ts): `data.available`.
        let probe = serde_json::json!({"context":{"userId":"u1"},"data":{"available":true}});
        let state = state_with(Arc::new(Fake {
            value: probe.clone(),
        }));
        let response = state
            .executive(
                &good_headers(),
                "acme",
                Some("accessOnly=true&metric=open-service-orders&fromAt=0&toAt=0"),
            )
            .await;
        assert_eq!(
            status_and_body(response).await,
            (StatusCode::OK, serde_json::to_string(&probe).unwrap())
        );

        // Evidence page (Completion-only): `data.evidence` rows.
        let evidence = serde_json::json!({"context":{"userId":"u1"},"data":{"evidence":[{"id":"o1","scheduled_at":1,"visit_completed_at":null,"status":"scheduled","version":1}]}});
        let state = state_with(Arc::new(Fake {
            value: evidence.clone(),
        }));
        let response = state
            .executive(
                &good_headers(),
                "acme",
                Some("metric=field-visit-completion&fromAt=0&toAt=86400000&evidenceLimit=25"),
            )
            .await;
        assert_eq!(
            status_and_body(response).await,
            (StatusCode::OK, serde_json::to_string(&evidence).unwrap())
        );
    }

    #[tokio::test]
    async fn error_branches_exact_bytes() {
        let aggregate = serde_json::json!({"context":{},"data":{"raw":[],"sources":[]}});
        let state = state_with(Arc::new(Fake { value: aggregate }));
        // Unknown Holding target and missing Host are both NOT_FOUND.
        assert_eq!(
            status_and_body(
                state
                    .executive(&good_headers(), "other", Some(AGGREGATE))
                    .await
            )
            .await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        assert_eq!(
            status_and_body(
                state
                    .executive(&HeaderMap::new(), "acme", Some(AGGREGATE))
                    .await
            )
            .await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        assert_eq!(
            status_and_body(
                state
                    .executive(&wrong_origin_headers(), "acme", Some(AGGREGATE))
                    .await
            )
            .await,
            (StatusCode::FORBIDDEN, ORIGIN_BODY.to_owned())
        );
        // Duplicate Host is malformed.
        let mut duplicate = good_headers();
        duplicate.append(header::HOST, "acme.jesadakorn.com".parse().unwrap());
        assert_eq!(
            status_and_body(state.executive(&duplicate, "acme", Some(AGGREGATE)).await).await,
            (StatusCode::UNPROCESSABLE_ENTITY, MALFORMED_BODY.to_owned())
        );
        // Closed registered query keys: unknown key and absent query alike.
        assert_eq!(
            status_and_body(
                state
                    .executive(
                        &good_headers(),
                        "acme",
                        Some("metric=open-service-orders&fromAt=0&toAt=86400000&sql=select")
                    )
                    .await
            )
            .await,
            (StatusCode::UNPROCESSABLE_ENTITY, QUERY_BODY.to_owned())
        );
        assert_eq!(
            status_and_body(state.executive(&good_headers(), "acme", None).await).await,
            (StatusCode::UNPROCESSABLE_ENTITY, QUERY_BODY.to_owned())
        );
        // Backend BusinessError passes through verbatim (status/code/message).
        let failing = state_with(Arc::new(FailFake));
        assert_eq!(
            status_and_body(
                failing
                    .executive(&good_headers(), "acme", Some(AGGREGATE))
                    .await
            )
            .await,
            (
                StatusCode::FORBIDDEN,
                "{\"error\":{\"code\":\"BACKEND_DENIED\",\"message\":\"Backend denied.\"}}"
                    .to_owned()
            )
        );
        // Backend data kind that does not match the admitted query is unavailable.
        let mismatched = state_with(Arc::new(Fake {
            value: serde_json::json!({"context":{},"data":{"available":true}}),
        }));
        assert_eq!(
            status_and_body(
                mismatched
                    .executive(&good_headers(), "acme", Some(AGGREGATE))
                    .await
            )
            .await,
            (StatusCode::SERVICE_UNAVAILABLE, SOURCE_BODY.to_owned())
        );
    }

    #[tokio::test]
    async fn target_and_origin_precede_query_admission() {
        let state = state_with(Arc::new(Fake {
            value: serde_json::json!({"context":{},"data":{"raw":[],"sources":[]}}),
        }));
        // Predecessor order: unknown target wins over a bad query (404, not 422).
        assert_eq!(
            status_and_body(
                state
                    .executive(&good_headers(), "other", Some("sql=select"))
                    .await
            )
            .await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        // Predecessor order: wrong Origin wins over a bad query (403, not 422).
        assert_eq!(
            status_and_body(
                state
                    .executive(&wrong_origin_headers(), "acme", Some("sql=select"))
                    .await
            )
            .await,
            (StatusCode::FORBIDDEN, ORIGIN_BODY.to_owned())
        );
    }
}
