//! Owner-local axum ingress for the native release-acceptance reads.
//!
//! Transport facts only: exact registered Host/Holding target, exact
//! configured origin, one bounded Company header and one bounded typed read
//! request. The router never mints review authority and contains no SQL; the
//! retained TypeScript application keeps every authority and blocker
//! decision, exactly as before the cutover.

use crate::adapters::native_release_acceptance_read::application::{
    SharedReleaseAcceptanceRead,
};
use crate::adapters::native_release_acceptance_read::domain::{
    parse_scope, request_invalid, unavailable, valid_company, valid_id, valid_slug,
    ReleaseAcceptanceReadKind,
};
use crate::adapters::native_release_acceptance_read::postgres::PgReleaseAcceptanceRead;
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes, header, routing::post, serde_json, HeaderMap, HeaderName, HeaderValue,
    IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

const BODY_LIMIT: usize = 16 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

#[derive(Clone, Debug)]
pub struct ReleaseAcceptanceReadTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct ReadState {
    targets: BTreeMap<(String, String), (String, SharedReleaseAcceptanceRead)>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    request_invalid()
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLATFORM_RELEASE_ACCEPTANCE_READ_CONFIG_INVALID",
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

/// Same origin rule as the owner's engineering read router: the isolated
/// local gateway origin or an exact registered https Holding origin.
fn valid_origin(origin: &str) -> bool {
    if matches!(origin, "http://127.0.0.1:3104" | "http://localhost:3104") {
        return true;
    }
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

fn build_state(
    entries: Vec<(ReleaseAcceptanceReadTarget, SharedReleaseAcceptanceRead)>,
) -> Result<Arc<ReadState>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader) in entries {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    (target.origin.clone(), reader),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Arc::new(ReadState {
        targets: configured,
    }))
}

fn build_router(state: Arc<ReadState>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/platform/release-acceptance/read",
            post(read_release_acceptance),
        )
        .with_state(state)
}

pub fn router_with_reader(
    reader: SharedReleaseAcceptanceRead,
    targets: Vec<ReleaseAcceptanceReadTarget>,
) -> Result<Router, BusinessError> {
    Ok(build_router(build_state(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )?))
}

pub fn router(
    pool: DatabasePool,
    targets: Vec<ReleaseAcceptanceReadTarget>,
) -> Result<Router, BusinessError> {
    router_with_reader(Arc::new(PgReleaseAcceptanceRead::new(pool)), targets)
}

/// One owner reader/pool per registered Holding.
pub fn router_for_holdings(
    targets: Vec<(ReleaseAcceptanceReadTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    Ok(build_router(build_state(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    Arc::new(PgReleaseAcceptanceRead::new(pool)) as SharedReleaseAcceptanceRead,
                )
            })
            .collect(),
    )?))
}

fn target<'a>(
    state: &'a ReadState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a (String, SharedReleaseAcceptanceRead), BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

async fn bounded_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    if request.uri().query().is_some() {
        return Err(malformed());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    let body: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
    if !body.is_object() {
        return Err(malformed());
    }
    Ok(body)
}

fn exact_fields(body: &serde_json::Value, allowed: &[&str]) -> Result<(), BusinessError> {
    if body
        .as_object()
        .is_some_and(|object| object.keys().all(|key| allowed.contains(&key.as_str())))
    {
        return Ok(());
    }
    Err(malformed())
}

fn field<'a>(body: &'a serde_json::Value, name: &str) -> Result<&'a str, BusinessError> {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .filter(|value| valid_id(value))
        .ok_or_else(malformed)
}

async fn read_release_acceptance(
    State(state): State<Arc<ReadState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (origin_expected, reader) = target(&state, &headers, &slug)?;
        let origin = unique_header(&headers, ORIGIN_HEADER)?.ok_or_else(forbidden)?;
        if origin != origin_expected {
            return Err(forbidden());
        }
        let company = unique_header(&headers, CONTEXT_COMPANY)?
            .filter(|value| valid_company(value))
            .ok_or_else(malformed)?
            .to_owned();
        let body = bounded_body(request).await?;
        let kind = ReleaseAcceptanceReadKind::parse(
            body.get("kind")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(malformed)?,
        )?;
        let data = match kind {
            ReleaseAcceptanceReadKind::InputFacts => {
                exact_fields(&body, &["kind", "scope"])?;
                let scope = parse_scope(
                    body.get("scope")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(malformed)?,
                )?;
                let facts = reader.input_facts(&company, scope).await?;
                serde_json::to_value(&facts).map_err(|_| unavailable())?
            }
            ReleaseAcceptanceReadKind::Row => {
                exact_fields(&body, &["kind", "scope", "releaseId"])?;
                let scope = parse_scope(
                    body.get("scope")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(malformed)?,
                )?;
                let release_id = match body.get("releaseId") {
                    Some(value) => Some(
                        value
                            .as_str()
                            .filter(|candidate| valid_id(candidate))
                            .ok_or_else(malformed)?
                            .to_owned(),
                    ),
                    None => None,
                };
                let row = reader.row(&company, release_id.as_deref(), scope).await?;
                serde_json::json!({"row": row})
            }
            ReleaseAcceptanceReadKind::Latest => {
                exact_fields(&body, &["kind", "scope"])?;
                let scope = parse_scope(
                    body.get("scope")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(malformed)?,
                )?;
                let latest = reader.latest(&company, scope).await?;
                serde_json::json!({"latest": latest.map(|id| serde_json::json!({"id": id}))})
            }
            ReleaseAcceptanceReadKind::Reviews => {
                exact_fields(&body, &["kind", "releaseId", "requestedBy"])?;
                let release_id = field(&body, "releaseId")?.to_owned();
                let requested_by = field(&body, "requestedBy")?.to_owned();
                let reviews = reader.reviews(&company, &release_id, &requested_by).await?;
                serde_json::to_value(serde_json::json!({"reviews": reviews}))
                    .map_err(|_| unavailable())?
            }
            ReleaseAcceptanceReadKind::EvidenceRow => {
                exact_fields(&body, &["kind", "releaseId"])?;
                let release_id = field(&body, "releaseId")?.to_owned();
                let row = reader.evidence_row(&company, &release_id).await?;
                serde_json::json!({"evidenceRow": row})
            }
            ReleaseAcceptanceReadKind::FinanceOwner => {
                exact_fields(&body, &["kind", "targetId"])?;
                let target_id = field(&body, "targetId")?.to_owned();
                let row = reader.finance_owner(&company, &target_id).await?;
                serde_json::json!({"row": row})
            }
        };
        Ok::<_, BusinessError>(serde_json::json!({"data": data}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_release_acceptance_read::application::{
        ReleaseAcceptanceRead, ReleaseAcceptanceReadFuture,
    };
    use crate::adapters::native_release_acceptance_read::domain::{
        BranchesFact, CurrencyFact, FinanceOwnerRow, ReleaseEvidenceRow, ReleaseInputFacts,
        ReleaseReviewRow, ReleaseRow, RevisionFact, SetupFact,
    };
    use crate::adapters::release_predicate::ReleaseScopeVersion;
    use erpx_platform_runtime_server::public::http_support::body;

    struct Fixed;
    struct Down;

    impl ReleaseAcceptanceRead for Fixed {
        fn input_facts<'a>(
            &'a self,
            _company: &'a str,
            _scope: ReleaseScopeVersion,
        ) -> ReleaseAcceptanceReadFuture<'a, ReleaseInputFacts> {
            Box::pin(async {
                Ok(ReleaseInputFacts {
                    revision: Some(RevisionFact { revision: 3 }),
                    setup: Some(SetupFact {
                        version: 2,
                        status: "accepted".into(),
                    }),
                    branches: Some(BranchesFact { count: 1 }),
                    currency: Some(CurrencyFact { compatible: true }),
                })
            })
        }

        fn row<'a>(
            &'a self,
            _company: &'a str,
            release_id: Option<&'a str>,
            _scope: ReleaseScopeVersion,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseRow>> {
            Box::pin(async move {
                Ok(release_id.map(|id| ReleaseRow {
                    id: id.to_owned(),
                    company_id: "company-001".into(),
                    scope_version: "thai-hotel-v1-crm-analytics".into(),
                    software_version: "release-x".into(),
                    configuration_revision: 3,
                    setup_version: 2,
                    evidence_sha256: "a".repeat(64),
                    evidence_json: "[]".into(),
                    requested_by: "user-001".into(),
                    version: 1,
                    revoked_at: None,
                    reason: "because".into(),
                    created_at: 10,
                    updated_at: 10,
                }))
            })
        }

        fn latest<'a>(
            &'a self,
            _company: &'a str,
            _scope: ReleaseScopeVersion,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<String>> {
            Box::pin(async { Ok(Some("release-001".into())) })
        }

        fn reviews<'a>(
            &'a self,
            _company: &'a str,
            _release_id: &'a str,
            _requested_by: &'a str,
        ) -> ReleaseAcceptanceReadFuture<'a, Vec<ReleaseReviewRow>> {
            Box::pin(async {
                Ok(vec![ReleaseReviewRow {
                    criterion_id: "hotel".into(),
                    state: "passed".into(),
                    reviewer_id: "user-002".into(),
                    reason: "ok".into(),
                    reviewed_at: 11,
                    authority_current: true,
                }])
            })
        }

        fn evidence_row<'a>(
            &'a self,
            _company: &'a str,
            _release_id: &'a str,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseEvidenceRow>> {
            Box::pin(async {
                Ok(Some(ReleaseEvidenceRow {
                    version: 4,
                    revoked_at: None,
                }))
            })
        }

        fn finance_owner<'a>(
            &'a self,
            company: &'a str,
            _target_id: &'a str,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<FinanceOwnerRow>> {
            Box::pin(async move {
                Ok(Some(FinanceOwnerRow {
                    company_id: company.to_owned(),
                    branch_id: None,
                    department_id: None,
                    version: 4,
                }))
            })
        }
    }

    impl ReleaseAcceptanceRead for Down {
        fn input_facts<'a>(
            &'a self,
            _company: &'a str,
            _scope: ReleaseScopeVersion,
        ) -> ReleaseAcceptanceReadFuture<'a, ReleaseInputFacts> {
            Box::pin(async { Err(unavailable()) })
        }

        fn row<'a>(
            &'a self,
            _company: &'a str,
            _release_id: Option<&'a str>,
            _scope: ReleaseScopeVersion,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseRow>> {
            Box::pin(async { Err(unavailable()) })
        }

        fn latest<'a>(
            &'a self,
            _company: &'a str,
            _scope: ReleaseScopeVersion,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<String>> {
            Box::pin(async { Err(unavailable()) })
        }

        fn reviews<'a>(
            &'a self,
            _company: &'a str,
            _release_id: &'a str,
            _requested_by: &'a str,
        ) -> ReleaseAcceptanceReadFuture<'a, Vec<ReleaseReviewRow>> {
            Box::pin(async { Err(unavailable()) })
        }

        fn evidence_row<'a>(
            &'a self,
            _company: &'a str,
            _release_id: &'a str,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<ReleaseEvidenceRow>> {
            Box::pin(async { Err(unavailable()) })
        }

        fn finance_owner<'a>(
            &'a self,
            _company: &'a str,
            _target_id: &'a str,
        ) -> ReleaseAcceptanceReadFuture<'a, Option<FinanceOwnerRow>> {
            Box::pin(async { Err(unavailable()) })
        }
    }

    fn target() -> ReleaseAcceptanceReadTarget {
        ReleaseAcceptanceReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "http://127.0.0.1:3104".into(),
        }
    }

    fn state(reader: SharedReleaseAcceptanceRead) -> Arc<ReadState> {
        build_state(vec![(target(), reader)]).unwrap()
    }

    fn request(host: &str, origin: &str, company: &str, value: serde_json::Value) -> Request {
        Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/platform/release-acceptance/read")
            .header("host", host)
            .header("origin", origin)
            .header("x-erpx-context-company", company)
            .body(body::Body::from(serde_json::to_vec(&value).unwrap()))
            .unwrap()
    }

    async fn payload(response: Response) -> (StatusCode, serde_json::Value) {
        let status = response.status();
        let bytes = body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn reads_return_the_retained_shapes() {
        let fixed: SharedReleaseAcceptanceRead = Arc::new(Fixed);
        let (status, value) = payload(
            read_release_acceptance(
                State(state(fixed.clone())),
                Path("acme".to_owned()),
                request(
                    "acme.example.test",
                    "http://127.0.0.1:3104",
                    "company-001",
                    serde_json::json!({"kind": "input-facts", "scope": "thai-hotel-v1-crm-analytics"}),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["revision"]["revision"], 3);
        assert_eq!(value["data"]["setup"]["status"], "accepted");
        assert_eq!(value["data"]["branches"]["count"], 1);
        assert_eq!(value["data"]["currency"]["compatible"], true);

        let (status, value) = payload(
            read_release_acceptance(
                State(state(fixed.clone())),
                Path("acme".to_owned()),
                request(
                    "acme.example.test",
                    "http://127.0.0.1:3104",
                    "company-001",
                    serde_json::json!({"kind": "reviews", "releaseId": "release-001", "requestedBy": "user-001"}),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["reviews"][0]["criterion_id"], "hotel");
        assert_eq!(value["data"]["reviews"][0]["authority_current"], true);
    }

    #[tokio::test]
    async fn read_fails_closed_on_target_origin_and_request() {
        let fixed: SharedReleaseAcceptanceRead = Arc::new(Fixed);
        let cases: Vec<(&str, &str, &str, serde_json::Value, StatusCode)> = vec![
            (
                "other.example.test",
                "http://127.0.0.1:3104",
                "company-001",
                serde_json::json!({"kind": "latest", "scope": "thai-hotel-v1-crm-analytics"}),
                StatusCode::NOT_FOUND,
            ),
            (
                "acme.example.test",
                "https://evil.example.test",
                "company-001",
                serde_json::json!({"kind": "latest", "scope": "thai-hotel-v1-crm-analytics"}),
                StatusCode::FORBIDDEN,
            ),
            (
                "acme.example.test",
                "http://127.0.0.1:3104",
                "x'. DROP",
                serde_json::json!({"kind": "latest", "scope": "thai-hotel-v1-crm-analytics"}),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                "acme.example.test",
                "http://127.0.0.1:3104",
                "company-001",
                serde_json::json!({"kind": "nope"}),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                "acme.example.test",
                "http://127.0.0.1:3104",
                "company-001",
                serde_json::json!({"kind": "latest", "scope": "other"}),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                "acme.example.test",
                "http://127.0.0.1:3104",
                "company-001",
                serde_json::json!({"kind": "latest", "scope": "thai-hotel-v1-crm-analytics", "extra": 1}),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
            (
                "acme.example.test",
                "http://127.0.0.1:3104",
                "company-001",
                serde_json::json!({"kind": "reviews", "releaseId": "release-001"}),
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
        ];
        for (host, origin, company, value, expected) in cases {
            let (status, _) = payload(
                read_release_acceptance(
                    State(state(fixed.clone())),
                    Path("acme".to_owned()),
                    request(host, origin, company, value),
                )
                .await,
            )
            .await;
            assert_eq!(status, expected);
        }

        let (status, value) = payload(
            read_release_acceptance(
                State(state(Arc::new(Down))),
                Path("acme".to_owned()),
                request(
                    "acme.example.test",
                    "http://127.0.0.1:3104",
                    "company-001",
                    serde_json::json!({"kind": "latest", "scope": "thai-hotel-v1-crm-analytics"}),
                ),
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "PLATFORM_RELEASE_ACCEPTANCE_READ_UNAVAILABLE"
        );
    }

    #[test]
    fn configuration_is_closed() {
        let reader: SharedReleaseAcceptanceRead = Arc::new(Fixed);
        assert!(router_with_reader(reader.clone(), vec![target()]).is_ok());
        assert!(router_with_reader(reader.clone(), vec![]).is_err());
        assert!(router_with_reader(reader.clone(), vec![target(), target()]).is_err());
        assert!(router_with_reader(
            reader,
            vec![ReleaseAcceptanceReadTarget {
                host: "acme.example.test".into(),
                holding_slug: "ACME".into(),
                origin: "http://127.0.0.1:3104".into(),
            }],
        )
        .is_err());
    }
}
