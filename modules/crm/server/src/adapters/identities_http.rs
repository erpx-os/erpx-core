use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const QUERY_LIMIT: usize = 2 * 1024;

pub type CrmIdentitiesHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CrmIdentitiesReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct CrmIdentitiesHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl CrmIdentitiesHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait CrmIdentitiesHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: CrmIdentitiesReadRequest<'a>,
    ) -> CrmIdentitiesHttpFuture<'a, CrmIdentitiesHttpResponse>;
}

pub struct CrmIdentitiesHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CrmIdentitiesHttpBackend>,
}

struct CrmIdentitiesHttpState {
    targets: BTreeMap<(String, String), CrmIdentitiesHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "CRM_IDENTITIES_REQUEST_INVALID",
        "Use one bounded CRM identities read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_IDENTITIES_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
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
                (1..=5).contains(&port.chars().count()) && port.bytes().all(|byte| byte.is_ascii_digit())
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

fn target<'a>(
    state: &'a CrmIdentitiesHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CrmIdentitiesHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn identities_query(request: &Request) -> Result<(), BusinessError> {
    if request
        .uri()
        .query()
        .is_some_and(|raw| raw.chars().count() > QUERY_LIMIT || !raw.is_empty())
    {
        return Err(malformed());
    }
    Ok(())
}

pub fn crm_identities_http_router(
    targets: Vec<CrmIdentitiesHttpTarget>,
) -> Result<Router, BusinessError> {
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
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/crm/identities",
            get(read_identities),
        )
        .with_state(Arc::new(CrmIdentitiesHttpState {
            targets: configured,
        })))
}

async fn read_identities(
    State(state): State<Arc<CrmIdentitiesHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        identities_query(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        target
            .backend
            .read(CrmIdentitiesReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
            })
            .await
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
    use erpx_platform_runtime_server::public::http_support::Body;

    fn target(host: &str, slug: &str, origin: &str) -> CrmIdentitiesHttpTarget {
        CrmIdentitiesHttpTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            origin: origin.to_owned(),
            backend: Arc::new(NeverBackend),
        }
    }

    #[test]
    fn router_accepts_exact_distinct_targets_only() {
        assert!(crm_identities_http_router(vec![target(
            "acme.jesadakorn.com",
            "acme",
            "https://acme.jesadakorn.com"
        )])
        .is_ok());
        assert!(crm_identities_http_router(vec![]).is_err());
        assert!(crm_identities_http_router(vec![
            target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
            target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
        ])
        .is_err());
        assert!(crm_identities_http_router(vec![target(
            "acme.jesadakorn.com",
            "acme",
            "http://acme.jesadakorn.com"
        )])
        .is_err());
    }

    struct NeverBackend;
    impl CrmIdentitiesHttpBackend for NeverBackend {
        fn read<'a>(
            &'a self,
            _request: CrmIdentitiesReadRequest<'a>,
        ) -> CrmIdentitiesHttpFuture<'a, CrmIdentitiesHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn query_accepts_no_parameters_and_rejects_everything_else() {
        let request = |uri: &str| {
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request")
        };
        assert!(identities_query(&request("/crm/identities")).is_ok());
        assert!(identities_query(&request("/crm/identities?")).is_ok());
        assert!(identities_query(&request("/crm/identities?view=accounts")).is_err());
        assert!(identities_query(&request("/crm/identities?id=account-1")).is_err());
    }

    #[test]
    fn envelope_carries_data_and_context_only() {
        let reply = CrmIdentitiesHttpResponse {
            data: serde_json::json!({"accounts":[],"contacts":[],"customers":[],"guestLinks":[],"canReview":false,"canCreate":true,"canGuestReview":false}),
            context: serde_json::json!({"companyId":"company"}),
        };
        assert_eq!(
            reply.value(),
            serde_json::json!({
                "data":{"accounts":[],"contacts":[],"customers":[],"guestLinks":[],"canReview":false,"canCreate":true,"canGuestReview":false},
                "context":{"companyId":"company"}
            })
        );
    }
}
