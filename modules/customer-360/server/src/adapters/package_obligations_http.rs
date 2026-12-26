//! Native portal package-obligations HTTP ingress.
//!
//! Transport facts only, mirroring the read-plan route: exact registered
//! Host/Holding target, exact browser Origin when present, the registered
//! Holding Company carried on `x-erpx-context-company`, and a closed empty
//! or `{now}` JSON body. No Company binding, SQL or relation name is
//! accepted from the wire. The backend (composition) owns the connection,
//! authority and transaction and returns the executing handler's fact rows.
use crate::adapters::package_obligations::PortalPackageObligationFact;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, json, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type PortalPackageObligationsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition backend: runs the executing read for the one registered
/// Holding Company and returns fact rows as data.
pub trait PortalPackageObligationsBackend: Send + Sync {
    fn facts<'a>(
        &'a self,
        company_id: &'a str,
    ) -> PortalPackageObligationsFuture<'a, Vec<PortalPackageObligationFact>>;
}

/// One exact registered Holding target. `company_id` is the only Company
/// this target may read; it is never taken from the body.
pub struct PortalPackageObligationsTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub company_id: String,
    pub backend: Arc<dyn PortalPackageObligationsBackend>,
}

struct PortalPackageObligationsState {
    targets: BTreeMap<(String, String), PortalPackageObligationsTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_360_PACKAGE_OBLIGATIONS_INVALID",
        "Use one registered Customer 360 package-obligations request.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn company_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CUSTOMER_360_PACKAGE_OBLIGATIONS_COMPANY_INVALID",
        "Use the registered Holding Company.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_360_PACKAGE_OBLIGATIONS_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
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

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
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
        Json(json!({"error":{"code":error.code,"message":error.message}})),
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

/// Pure ingress decision plus backend read, shared by the router and tests.
/// The Company bind always comes from the registered target.
async fn facts_request(
    state: &PortalPackageObligationsState,
    headers: &HeaderMap,
    slug: &str,
    query: Option<&str>,
    bytes: &[u8],
) -> Result<serde_json::Value, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    if unique_header(headers, header::ORIGIN)?.is_some_and(|value| value != target.origin) {
        return Err(origin_forbidden());
    }
    if unique_header(headers, HeaderName::from_static("x-erpx-context-company"))?
        != Some(target.company_id.as_str())
    {
        return Err(company_invalid());
    }
    if query.is_some_and(|value| !value.is_empty()) {
        return Err(invalid());
    }
    if !bytes.is_empty() {
        let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        let object = value.as_object().ok_or_else(invalid)?;
        if object.keys().any(|key| key != "now") {
            return Err(invalid());
        }
        if let Some(now) = object.get("now")
            && !now.as_i64().is_some_and(|value| value >= 0)
        {
            return Err(invalid());
        }
    }
    let facts = target.backend.facts(&target.company_id).await?;
    Ok(json!({"data":{"facts":facts}}))
}

async fn read_facts(
    State(state): State<Arc<PortalPackageObligationsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = match to_bytes(body, BODY_LIMIT).await {
        Ok(bytes) => bytes,
        Err(_) => return error_response(invalid()),
    };
    match facts_request(&state, &parts.headers, &slug, parts.uri.query(), &bytes).await {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

/// Build the owner router for exact registered Holding targets. Duplicates,
/// empty hosts, bad slugs/origins and empty Companies fail closed.
pub fn router_for_holdings(
    targets: Vec<PortalPackageObligationsTarget>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || target.company_id.is_empty()
            || map
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/customer-360/package-obligations",
            post(read_facts),
        )
        .with_state(Arc::new(PortalPackageObligationsState { targets: map })))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "acme.example.test";
    const SLUG: &str = "acme";
    const ORIGIN: &str = "https://acme.example.test";
    const COMPANY: &str = "company";

    struct StubBackend;
    impl PortalPackageObligationsBackend for StubBackend {
        fn facts<'a>(
            &'a self,
            company_id: &'a str,
        ) -> PortalPackageObligationsFuture<'a, Vec<PortalPackageObligationFact>> {
            Box::pin(async move {
                assert_eq!(company_id, COMPANY);
                Ok(vec![
                    PortalPackageObligationFact {
                        kind: "action".into(),
                        id: "action-1".into(),
                        fact: json!({"id":"action-1"}),
                        pending: Some(true),
                    },
                    PortalPackageObligationFact {
                        kind: "acknowledgement".into(),
                        id: "ack-1".into(),
                        fact: json!({"id":"ack-1"}),
                        pending: Some(false),
                    },
                ])
            })
        }
    }

    fn target() -> PortalPackageObligationsTarget {
        PortalPackageObligationsTarget {
            host: HOST.into(),
            holding_slug: SLUG.into(),
            origin: ORIGIN.into(),
            company_id: COMPANY.into(),
            backend: Arc::new(StubBackend),
        }
    }

    fn state() -> PortalPackageObligationsState {
        PortalPackageObligationsState {
            targets: BTreeMap::from([((HOST.to_owned(), SLUG.to_owned()), target())]),
        }
    }

    fn headers(host: &str, origin: Option<&str>, company: Option<&str>) -> HeaderMap {
        let mut map = HeaderMap::new();
        map.insert(header::HOST, HeaderValue::from_str(host).expect("host"));
        if let Some(origin) = origin {
            map.insert(
                header::ORIGIN,
                HeaderValue::from_str(origin).expect("origin"),
            );
        }
        if let Some(company) = company {
            map.insert(
                HeaderName::from_static("x-erpx-context-company"),
                HeaderValue::from_str(company).expect("company"),
            );
        }
        map
    }

    #[tokio::test]
    async fn facts_are_returned_for_the_registered_target_company_only() {
        let state = state();
        let reply = facts_request(
            &state,
            &headers(HOST, Some(ORIGIN), Some(COMPANY)),
            SLUG,
            None,
            b"{\"now\":1800000000000}",
        )
        .await
        .expect("facts");
        assert_eq!(reply["data"]["facts"][0]["kind"], "action");
        assert_eq!(reply["data"]["facts"][0]["fact"]["id"], "action-1");
        assert_eq!(reply["data"]["facts"][1]["pending"], false);
        // Empty body is the same closed request.
        assert!(
            facts_request(&state, &headers(HOST, None, Some(COMPANY)), SLUG, None, b"")
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn exact_target_facts_and_closed_body_are_enforced() {
        let state = state();
        let ok = headers(HOST, Some(ORIGIN), Some(COMPANY));
        assert!(
            facts_request(
                &state,
                &headers("other.example.test", Some(ORIGIN), Some(COMPANY)),
                SLUG,
                None,
                b"{}"
            )
            .await
            .is_err()
        );
        assert!(
            facts_request(&state, &ok, "other", None, b"{}")
                .await
                .is_err()
        );
        assert!(
            facts_request(
                &state,
                &headers(HOST, Some("https://evil.example.test"), Some(COMPANY)),
                SLUG,
                None,
                b"{}"
            )
            .await
            .is_err()
        );
        assert!(
            facts_request(
                &state,
                &headers(HOST, Some(ORIGIN), Some("other")),
                SLUG,
                None,
                b"{}"
            )
            .await
            .is_err()
        );
        assert!(
            facts_request(&state, &headers(HOST, None, None), SLUG, None, b"{}")
                .await
                .is_err()
        );
        assert!(
            facts_request(&state, &ok, SLUG, Some("x=1"), b"{}")
                .await
                .is_err()
        );
        assert!(
            facts_request(&state, &ok, SLUG, None, b"{\"companyId\":\"other\"}")
                .await
                .is_err()
        );
        assert!(
            facts_request(&state, &ok, SLUG, None, b"{\"now\":-1}")
                .await
                .is_err()
        );
        assert!(
            facts_request(&state, &ok, SLUG, None, b"{\"now\":\"soon\"}")
                .await
                .is_err()
        );
        assert!(
            facts_request(&state, &ok, SLUG, None, b"not json")
                .await
                .is_err()
        );
        assert!(facts_request(&state, &ok, SLUG, None, b"[]").await.is_err());
    }

    #[test]
    fn router_configuration_fails_closed_on_duplicates_and_bad_targets() {
        assert!(router_for_holdings(vec![target()]).is_ok());
        assert!(router_for_holdings(vec![target(), target()]).is_err());
        assert!(
            router_for_holdings(vec![PortalPackageObligationsTarget {
                host: String::new(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            router_for_holdings(vec![PortalPackageObligationsTarget {
                holding_slug: "Bad".into(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            router_for_holdings(vec![PortalPackageObligationsTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            router_for_holdings(vec![PortalPackageObligationsTarget {
                company_id: String::new(),
                ..target()
            }])
            .is_err()
        );
    }
}
