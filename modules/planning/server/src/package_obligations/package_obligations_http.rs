//! Owner-local HTTP ingress for the native Planning package-obligations read.
//!
//! Transport facts only, mirroring the customer-360 portal obligations route
//! and the Planning evidence router: an exact registered Host/Holding
//! target, the exact browser Origin when present, the registered Holding
//! Company carried on `x-erpx-context-company`, and a closed JSON body of
//! `{packageId, packageVersion, now, moduleId?}`. No Company binding, SQL or
//! relation name is accepted from the wire. Composition owns the Account
//! session, the serializable transaction and the source locks behind
//! [`PlanningPackageObligationsBackend`]; the backend runs the executing
//! owner handler and returns the retained report as data.
use crate::package_obligations::domain_package_obligations::MAX_SAFE_NOW;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, json, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

fn within_body_limit(body: &[u8]) -> bool {
    std::str::from_utf8(body).is_ok_and(|text| text.chars().count() <= BODY_LIMIT)
}
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

pub type PlanningPackageObligationsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// One closed obligations request handed to the composition backend. The
/// Company always comes from the registered target, never from the body.
pub struct PlanningPackageObligationsRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub company_id: &'a str,
    pub package_id: &'a str,
    pub package_version: i64,
    pub module_id: &'a str,
    pub now: i64,
}

#[derive(Clone, Debug)]
pub struct PlanningPackageObligationsResponse {
    /// Owner report data. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl PlanningPackageObligationsResponse {
    pub fn value(self) -> serde_json::Value {
        json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned session, transaction and source-lock adapter.
pub trait PlanningPackageObligationsBackend: Send + Sync {
    fn obligations<'a>(
        &'a self,
        request: PlanningPackageObligationsRequest<'a>,
    ) -> PlanningPackageObligationsFuture<'a, PlanningPackageObligationsResponse>;
}

/// One exact registered Holding target. `company_id` is the only Company
/// this target may read.
pub struct PlanningPackageObligationsTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub company_id: String,
    pub backend: Arc<dyn PlanningPackageObligationsBackend>,
}

pub struct PlanningPackageObligationsState {
    targets: BTreeMap<(String, String), PlanningPackageObligationsTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_PACKAGE_OBLIGATIONS_INVALID",
        "Use one registered Planning package-obligations request.",
    )
}

fn response_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_PACKAGE_OBLIGATIONS_RESPONSE_INVALID",
        "The native Planning obligations report was invalid.",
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
        "PLANNING_PACKAGE_OBLIGATIONS_COMPANY_INVALID",
        "Use the registered Holding Company.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_PACKAGE_OBLIGATIONS_CONFIGURATION_INVALID",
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

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

struct BodyInput {
    package_id: String,
    package_version: i64,
    module_id: String,
    now: i64,
}

/// Closed body parse: required `packageId`/`packageVersion`/`now`, optional
/// `moduleId` defaulting to the owner module. Scope semantics (closed
/// package list, version, clock range) stay in the domain gate the backend
/// runs; this layer only proves shape.
fn parse_body(bytes: &[u8]) -> Result<BodyInput, BusinessError> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    let object = value.as_object().ok_or_else(invalid)?;
    if object
        .keys()
        .any(|key| !matches!(key.as_str(), "packageId" | "packageVersion" | "now" | "moduleId"))
    {
        return Err(invalid());
    }
    let package_id = object
        .get("packageId")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .ok_or_else(invalid)?
        .to_owned();
    let package_version = object
        .get("packageVersion")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(invalid)?;
    let now = object
        .get("now")
        .and_then(serde_json::Value::as_i64)
        .filter(|value| (0..=MAX_SAFE_NOW).contains(value))
        .ok_or_else(invalid)?;
    let module_id = match object.get("moduleId") {
        Some(value) => value
            .as_str()
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .ok_or_else(invalid)?
            .to_owned(),
        None => crate::package_obligations::domain_package_obligations::MODULE_ID.to_owned(),
    };
    Ok(BodyInput {
        package_id,
        package_version,
        module_id,
        now,
    })
}

fn valid_report(
    data: &serde_json::Value,
    company_id: &str,
    package_id: &str,
    now: i64,
) -> bool {
    let Some(object) = data.as_object() else {
        return false;
    };
    object.len() == 6
        && object.get("companyId").and_then(serde_json::Value::as_str) == Some(company_id)
        && object.get("packageId").and_then(serde_json::Value::as_str) == Some(package_id)
        && object.get("moduleId").and_then(serde_json::Value::as_str)
            == Some(crate::package_obligations::domain_package_obligations::MODULE_ID)
        && object.get("observedAt").and_then(serde_json::Value::as_i64) == Some(now)
        && object
            .get("revision")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|revision| {
                revision.chars().count() == 64
                    && revision
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
        && object
            .get("outstanding")
            .and_then(serde_json::Value::as_u64)
            .is_some()
}

impl PlanningPackageObligationsState {
    pub fn new(
        targets: Vec<PlanningPackageObligationsTarget>,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || !valid_slug(&target.holding_slug)
                || !valid_origin(&target.origin)
                || target.company_id.is_empty()
                || target.company_id.chars().count() > 200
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

    /// Exact POST handler used by both the Router and owner tests.
    pub async fn obligations(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self.obligations_inner(headers, holding_slug, query, body).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn obligations_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<serde_json::Value, BusinessError> {
        if query.is_some() || !within_body_limit(body) {
            return Err(invalid());
        }
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        if unique_header(headers, header::ORIGIN.as_str())?
            .is_some_and(|value| value != target.origin)
        {
            return Err(origin_forbidden());
        }
        if unique_header(headers, CONTEXT_COMPANY.as_str())? != Some(target.company_id.as_str()) {
            return Err(company_invalid());
        }
        let input = parse_body(body)?;
        let response = target
            .backend
            .obligations(PlanningPackageObligationsRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers,
                company_id: &target.company_id,
                package_id: &input.package_id,
                package_version: input.package_version,
                module_id: &input.module_id,
                now: input.now,
            })
            .await?;
        if !valid_report(&response.data, &target.company_id, &input.package_id, input.now)
            || !response.context.is_object()
        {
            return Err(response_invalid());
        }
        Ok(response.value())
    }
}

pub fn planning_package_obligations_router(
    targets: Vec<PlanningPackageObligationsTarget>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/planning/package-obligations",
            post(read_obligations),
        )
        .with_state(Arc::new(PlanningPackageObligationsState::new(targets)?)))
}

async fn read_obligations(
    State(state): State<Arc<PlanningPackageObligationsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(ToOwned::to_owned);
    let result = async move {
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT * 4)
            .await
            .map_err(|_| invalid())?;
        state
            .obligations_inner(&headers, &slug, query.as_deref(), &bytes)
            .await
    };
    match result.await {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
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
    use crate::package_obligations::domain_package_obligations::obligation_revision;

    const HOST: &str = "acme.example.test";
    const SLUG: &str = "acme";
    const ORIGIN: &str = "https://acme.example.test";
    const COMPANY: &str = "company";

    struct StubBackend;
    impl PlanningPackageObligationsBackend for StubBackend {
        fn obligations<'a>(
            &'a self,
            request: PlanningPackageObligationsRequest<'a>,
        ) -> PlanningPackageObligationsFuture<'a, PlanningPackageObligationsResponse> {
            Box::pin(async move {
                assert_eq!(request.company_id, COMPANY);
                Ok(PlanningPackageObligationsResponse {
                    data: json!({
                        "companyId": request.company_id,
                        "packageId": request.package_id,
                        "moduleId": "planning",
                        "observedAt": request.now,
                        "revision": obligation_revision(request.company_id, request.package_version, &[]),
                        "outstanding": 0,
                    }),
                    context: json!({"userId": "planner"}),
                })
            })
        }
    }

    fn target() -> PlanningPackageObligationsTarget {
        PlanningPackageObligationsTarget {
            host: HOST.into(),
            holding_slug: SLUG.into(),
            origin: ORIGIN.into(),
            company_id: COMPANY.into(),
            backend: Arc::new(StubBackend),
        }
    }

    fn state() -> PlanningPackageObligationsState {
        PlanningPackageObligationsState::new(vec![target()]).expect("state")
    }

    fn headers(host: &str, origin: Option<&str>, company: Option<&str>) -> HeaderMap {
        let mut map = HeaderMap::new();
        map.insert(header::HOST, HeaderValue::from_str(host).expect("host"));
        if let Some(origin) = origin {
            map.insert(header::ORIGIN, HeaderValue::from_str(origin).expect("origin"));
        }
        if let Some(company) = company {
            map.insert(
                CONTEXT_COMPANY,
                HeaderValue::from_str(company).expect("company"),
            );
        }
        map
    }

    async fn body_of(response: Response) -> (StatusCode, serde_json::Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("body");
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        )
    }

    #[test]
    fn body_limit_counts_unicode_scalars_not_bytes() {
        let at_limit = "ก".repeat(BODY_LIMIT);
        assert!(at_limit.len() > BODY_LIMIT);
        assert!(within_body_limit(at_limit.as_bytes()));
        assert!(!within_body_limit("ก".repeat(BODY_LIMIT + 1).as_bytes()));
        assert!(!within_body_limit(&[0xff, 0xfe]));
    }

    #[tokio::test]
    async fn report_is_returned_for_the_registered_target_company_only() {
        let reply = state()
            .obligations(
                &headers(HOST, Some(ORIGIN), Some(COMPANY)),
                SLUG,
                None,
                br#"{"packageId":"manufacturing","packageVersion":1,"now":1800000000000}"#,
            )
            .await;
        let (status, body) = body_of(reply).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["data"]["companyId"], COMPANY);
        assert_eq!(body["data"]["packageId"], "manufacturing");
        assert_eq!(body["data"]["moduleId"], "planning");
        assert_eq!(body["data"]["observedAt"], 1800000000000i64);
        assert_eq!(body["data"]["outstanding"], 0);
        assert_eq!(body["data"]["revision"].as_str().unwrap().len(), 64);
        assert_eq!(body["context"]["userId"], "planner");
    }

    #[tokio::test]
    async fn exact_target_origin_company_and_closed_body_are_enforced() {
        let state = state();
        let body = br#"{"packageId":"manufacturing","packageVersion":1,"now":1}"#;
        for (headers, slug, query, payload, expected) in [
            (
                headers("other.example.test", Some(ORIGIN), Some(COMPANY)),
                SLUG,
                None,
                &body[..],
                StatusCode::NOT_FOUND,
            ),
            (headers(HOST, Some(ORIGIN), Some(COMPANY)), "other", None, &body[..], StatusCode::NOT_FOUND),
            (
                headers(HOST, Some("https://evil.example.test"), Some(COMPANY)),
                SLUG,
                None,
                &body[..],
                StatusCode::FORBIDDEN,
            ),
            (
                headers(HOST, Some(ORIGIN), Some("other")),
                SLUG,
                None,
                &body[..],
                StatusCode::FORBIDDEN,
            ),
            (headers(HOST, None, None), SLUG, None, &body[..], StatusCode::FORBIDDEN),
            (
                headers(HOST, Some(ORIGIN), Some(COMPANY)),
                SLUG,
                Some("x=1"),
                &body[..],
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                headers(HOST, Some(ORIGIN), Some(COMPANY)),
                SLUG,
                None,
                &br#"{"packageId":"manufacturing","packageVersion":1,"now":1,"companyId":"other"}"#[..],
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                headers(HOST, Some(ORIGIN), Some(COMPANY)),
                SLUG,
                None,
                &br#"{"packageId":"manufacturing","packageVersion":1,"now":-1}"#[..],
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                headers(HOST, Some(ORIGIN), Some(COMPANY)),
                SLUG,
                None,
                &br#"{"packageId":"manufacturing","packageVersion":1.5,"now":1}"#[..],
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                headers(HOST, Some(ORIGIN), Some(COMPANY)),
                SLUG,
                None,
                &br#"{"packageVersion":1,"now":1}"#[..],
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                headers(HOST, Some(ORIGIN), Some(COMPANY)),
                SLUG,
                None,
                &b"not json"[..],
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
        ] {
            let (status, _) = body_of(state.obligations(&headers, slug, query, payload).await).await;
            assert_eq!(status, expected);
        }
    }

    #[test]
    fn router_configuration_fails_closed_on_duplicates_and_bad_targets() {
        assert!(planning_package_obligations_router(vec![target()]).is_ok());
        assert!(planning_package_obligations_router(vec![target(), target()]).is_err());
        assert!(
            planning_package_obligations_router(vec![PlanningPackageObligationsTarget {
                host: String::new(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            planning_package_obligations_router(vec![PlanningPackageObligationsTarget {
                holding_slug: "Bad Slug".into(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            planning_package_obligations_router(vec![PlanningPackageObligationsTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
        assert!(
            planning_package_obligations_router(vec![PlanningPackageObligationsTarget {
                company_id: String::new(),
                ..target()
            }])
            .is_err()
        );
        assert!(planning_package_obligations_router(vec![]).is_err());
    }

    #[test]
    fn report_validation_rejects_foreign_or_malformed_reports() {
        let good = json!({
            "companyId": COMPANY,
            "packageId": "manufacturing",
            "moduleId": "planning",
            "observedAt": 7,
            "revision": "a".repeat(64),
            "outstanding": 3,
        });
        assert!(valid_report(&good, COMPANY, "manufacturing", 7));
        let mut mutations: Vec<serde_json::Value> = Vec::new();
        for (key, replacement) in [
            ("companyId", json!("foreign")),
            ("packageId", json!("finance")),
            ("moduleId", json!("manufacturing")),
            ("observedAt", json!(8)),
            ("revision", json!("XYZ")),
            ("revision", json!("A".repeat(64))),
            ("outstanding", json!(-1)),
            ("extra", json!(true)),
        ] {
            let mut mutated = good.clone();
            mutated[key] = replacement;
            mutations.push(mutated);
        }
        for mutated in &mutations {
            assert!(!valid_report(mutated, COMPANY, "manufacturing", 7));
        }
    }
}
