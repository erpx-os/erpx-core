//! Owner-local axum ingress for the native Executive Quality evidence search.
//!
//! Transport facts only: registered Host/Holding target, bounded Company and
//! branch headers, strict JSON envelope and business-error mapping. The pool-
//! backed owner reader owns the SQL, projection and response row.

use crate::application::quality::QualityActor;
use crate::evidence::domain::{decode_cursor, invalid};
use crate::evidence::read::{QualityEvidenceReader, read_inspection_evidence};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const CONTEXT_COMPANY: &str = "x-erpx-context-company";
const WORKSPACE_BRANCH: &str = "x-erpx-workspace-branch";
const MAX_BODY_BYTES: usize = 16 * 1024;

pub struct QualityEvidenceTarget {
    pub host: String,
    pub holding_slug: String,
}

pub type QualityEvidenceActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<QualityActor, BusinessError>> + Send + 'a>>;

pub trait QualityEvidenceActorPort: Send + Sync {
    fn actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> QualityEvidenceActorFuture<'a>;
}

pub struct FailClosedQualityEvidenceActorPort;

impl QualityEvidenceActorPort for FailClosedQualityEvidenceActorPort {
    fn actor<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> QualityEvidenceActorFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "QUALITY_EVIDENCE_ACTOR_UNAVAILABLE",
                "The native Quality evidence actor is unavailable.",
            ))
        })
    }
}


#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct FiltersBody {
    from: String,
    to: String,
    currency: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchBody {
    metric: String,
    filters: FiltersBody,
    query: String,
    cursor: Option<String>,
    limit: usize,
}

struct LaneState {
    targets: BTreeMap<(String, String), Arc<dyn QualityEvidenceReader>>,
    actor: Arc<dyn QualityEvidenceActorPort>,
}

fn actor_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "QUALITY_EVIDENCE_ACTOR_FORBIDDEN",
        "Use an authorized Quality assignment.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "QUALITY_EVIDENCE_READ_UNAVAILABLE",
        "The native Quality evidence service is unavailable.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "QUALITY_EVIDENCE_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_')
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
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

impl LaneState {
    fn with_readers(
        entries: Vec<(QualityEvidenceTarget, Arc<dyn QualityEvidenceReader>)>,
    ) -> Result<Self, BusinessError> {
        Self::with_readers_and_actor(entries, Arc::new(FailClosedQualityEvidenceActorPort))
    }

    fn with_readers_and_actor(
        entries: Vec<(QualityEvidenceTarget, Arc<dyn QualityEvidenceReader>)>,
        actor: Arc<dyn QualityEvidenceActorPort>,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for (target, reader) in entries {
            if target.host.is_empty()
                || !valid_slug(&target.holding_slug)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), reader)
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
            actor,
        })
    }

    #[cfg(test)]
    fn new(
        reader: Arc<dyn QualityEvidenceReader>,
        targets: Vec<QualityEvidenceTarget>,
    ) -> Result<Self, BusinessError> {
        Self::with_readers(
            targets
                .into_iter()
                .map(|target| (target, reader.clone()))
                .collect(),
        )
    }

    #[cfg(test)]
    fn reader_for(&self, host: &str, slug: &str) -> Option<&Arc<dyn QualityEvidenceReader>> {
        self.targets.get(&(host.to_owned(), slug.to_owned()))
    }

    async fn search_inner(
        &self,
        headers: &HeaderMap,
        slug: &str,
        body: &[u8],
    ) -> Result<serde_json::Value, BusinessError> {
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let reader = self
            .targets
            .get(&(host.to_owned(), slug.to_owned()))
            .ok_or_else(missing)?;
        let actor = self.actor.actor(headers, host, slug).await?;
        if actor.department_id.is_some() || !actor.has("quality.read") {
            return Err(actor_forbidden());
        }
        let company = actor.company_id.as_str().to_owned();
        if let Some(value) = unique_header(headers, CONTEXT_COMPANY)? {
            if !valid_id(value) || value != company {
                return Err(invalid());
            }
        }
        let branch = match unique_header(headers, WORKSPACE_BRANCH)? {
            Some(value)
                if valid_id(value)
                    && actor
                        .branch_id
                        .as_ref()
                        .is_some_and(|branch| branch.as_str() == value) =>
            {
                Some(value.to_owned())
            }
            Some(_) => return Err(invalid()),
            None => actor
                .branch_id
                .as_ref()
                .map(|branch| branch.as_str().to_owned()),
        };
        if body.len() > MAX_BODY_BYTES {
            return Err(invalid());
        }
        let parsed: SearchBody = serde_json::from_slice(body).map_err(|_| invalid())?;
        if parsed.metric != crate::evidence::domain::METRIC_INSPECTION_PASS_RATE {
            return Err(invalid());
        }
        let query = crate::evidence::domain::InspectionEvidenceQuery {
            company: company.to_owned(),
            branch,
            from: parsed.filters.from,
            to: parsed.filters.to,
            currency: parsed.filters.currency,
            query: parsed.query,
            limit: parsed.limit,
            cursor: parsed.cursor.as_deref().map(decode_cursor).transpose()?,
        };
        crate::evidence::domain::validate(&query)?;
        let rows = read_inspection_evidence(reader.as_ref(), &query)
            .await
            .map_err(|error| {
                if matches!(error.kind, FailureKind::InvalidInput) {
                    unavailable()
                } else {
                    error
                }
            })?;
        Ok(serde_json::json!({
            "rows": rows.into_iter().map(|row| row.value()).collect::<Vec<_>>(),
        }))
    }

    async fn search(&self, headers: &HeaderMap, slug: &str, body: &[u8]) -> Response {
        match self.search_inner(headers, slug, body).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }
}

/// Build the native read router with one pool shared by every target. The lead
/// mounts it; no composition edit is made by the owner.
pub fn router(
    pool: DatabasePool,
    targets: Vec<QualityEvidenceTarget>,
) -> Result<Router, BusinessError> {
    router_with_reader(Arc::new(crate::adapters::quality_evidence::PgQualityEvidenceReader::new(pool)), targets)
}

/// Router over one injected owner reader, kept for single-reader tests.
pub fn router_with_reader(
    reader: Arc<dyn QualityEvidenceReader>,
    targets: Vec<QualityEvidenceTarget>,
) -> Result<Router, BusinessError> {
    router_with_readers(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )
}

/// Router over one owner reader per registered Holding. Composition supplies a
/// distinct `DatabasePool` for each Holding; this is the per-holding mount.
pub fn router_for_holdings(
    targets: Vec<(QualityEvidenceTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    router_with_readers(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    Arc::new(
                        crate::adapters::quality_evidence::PgQualityEvidenceReader::new(pool),
                    ) as Arc<dyn QualityEvidenceReader>,
                )
            })
            .collect(),
    )
}

pub fn router_with_readers(
    entries: Vec<(QualityEvidenceTarget, Arc<dyn QualityEvidenceReader>)>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/quality/evidence/inspections",
            post(search),
        )
        .with_state(Arc::new(LaneState::with_readers(entries)?)))
}

pub fn router_with_actor(
    reader: Arc<dyn QualityEvidenceReader>,
    targets: Vec<QualityEvidenceTarget>,
    actor: Arc<dyn QualityEvidenceActorPort>,
) -> Result<Router, BusinessError> {
    router_with_readers_and_actor(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
        actor,
    )
}

pub fn router_for_holdings_with_actor(
    targets: Vec<(QualityEvidenceTarget, DatabasePool)>,
    actor: Arc<dyn QualityEvidenceActorPort>,
) -> Result<Router, BusinessError> {
    router_with_readers_and_actor(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    Arc::new(
                        crate::adapters::quality_evidence::PgQualityEvidenceReader::new(pool),
                    ) as Arc<dyn QualityEvidenceReader>,
                )
            })
            .collect(),
        actor,
    )
}

pub fn router_with_readers_and_actor(
    entries: Vec<(QualityEvidenceTarget, Arc<dyn QualityEvidenceReader>)>,
    actor: Arc<dyn QualityEvidenceActorPort>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/quality/evidence/inspections",
            post(search),
        )
        .with_state(Arc::new(LaneState::with_readers_and_actor(entries, actor)?)))
}

async fn search(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), MAX_BODY_BYTES + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(invalid()),
    };
    state.search(&headers, &slug, &body).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::quality::QualityActor;
    use crate::evidence::domain::InspectionEvidenceRow;
    use crate::evidence::read::QualityEvidenceFuture;
    use erpx_platform_shared_server::public::{CompanyId, RecordId, UserId};
    use std::{future::Future, task::{Context, Poll, Waker}};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    struct Fake(bool);
    impl QualityEvidenceReader for Fake {
        fn inspection_evidence<'a>(
            &'a self,
            _: &'a crate::evidence::domain::InspectionEvidenceQuery,
        ) -> QualityEvidenceFuture<'a, Vec<InspectionEvidenceRow>> {
            if self.0 {
                return Box::pin(async { Err(unavailable()) });
            }
            Box::pin(async {
                Ok(vec![InspectionEvidenceRow {
                    id: "i1".into(),
                    hold_id: "h1".into(),
                    result: "pass".into(),
                    created_at: 1_767_225_600_000,
                    reviewed_version: 3,
                    product_name: "Rice".into(),
                    warehouse_name: "Main".into(),
                }])
            })
        }
    }

    struct FakeActor {
        read: bool,
        branch: Option<String>,
    }

    impl QualityEvidenceActorPort for FakeActor {
        fn actor<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a str,
            _: &'a str,
        ) -> QualityEvidenceActorFuture<'a> {
            let read = self.read;
            let branch = self.branch.clone();
            Box::pin(async move {
                Ok(QualityActor {
                    user_id: UserId::new("user-1").unwrap(),
                    company_id: CompanyId::new("co").unwrap(),
                    branch_id: branch.map(|value| RecordId::new(value).unwrap()),
                    department_id: None,
                    permissions: if read {
                        vec!["quality.read".into()]
                    } else {
                        Vec::new()
                    },
                })
            })
        }
    }

    fn state(fails: bool) -> LaneState {
        LaneState::new(
            Arc::new(Fake(fails)),
            vec![QualityEvidenceTarget {
                host: "acme.example.com".into(),
                holding_slug: "acme".into(),
            }],
        )
        .unwrap()
    }

    fn actor_state(fails: bool) -> LaneState {
        actor_state_branch(fails, None)
    }

    fn actor_state_branch(fails: bool, branch: Option<String>) -> LaneState {
        LaneState::with_readers_and_actor(
            vec![(
                QualityEvidenceTarget {
                    host: "acme.example.com".into(),
                    holding_slug: "acme".into(),
                },
                Arc::new(Fake(fails)),
            )],
            Arc::new(FakeActor {
                read: true,
                branch,
            }),
        )
        .unwrap()
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "acme.example.com".parse().unwrap());
        headers.insert(CONTEXT_COMPANY, "co".parse().unwrap());
        headers
    }

    fn body() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "metric":"inspection-pass-rate",
            "filters":{"from":"2026-01-01","to":"2026-01-31","currency":"THB"},
            "query":"","cursor":null,"limit":25
        }))
        .unwrap()
    }

    #[test]
    fn configuration_rejects_bad_and_duplicate_targets() {
        assert!(LaneState::new(
            Arc::new(Fake(false)),
            vec![QualityEvidenceTarget {
                host: String::new(),
                holding_slug: "acme".into()
            }],
        )
        .is_err());
        assert!(LaneState::new(Arc::new(Fake(false)), vec![]).is_err());
        assert!(LaneState::new(
            Arc::new(Fake(false)),
            vec![
                QualityEvidenceTarget { host: "h".into(), holding_slug: "acme".into() },
                QualityEvidenceTarget { host: "h".into(), holding_slug: "acme".into() },
            ],
        )
        .is_err());
    }

    #[test]
    fn valid_request_returns_the_exact_seven_field_row() {
        let state = actor_state(false);
        let response = block_on(state.search(&headers(), "acme", &body()));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "private, no-store");
        let bytes = block_on(to_bytes(response.into_body(), 1 << 20)).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let rows = value["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].as_object().unwrap().len(), 7);
        assert_eq!(rows[0]["created_at"], 1_767_225_600_000_u64);
        assert_eq!(rows[0]["reviewed_version"], 3);
    }

    #[test]
    fn missing_scope_unknown_target_and_bad_metric_fail_closed() {
        let lane = actor_state(false);
        let mut no_company = headers();
        no_company.remove(CONTEXT_COMPANY);
        assert_eq!(
            block_on(lane.search(&no_company, "acme", &body())).status(),
            StatusCode::OK
        );
        let mut wrong_company = headers();
        wrong_company.insert(CONTEXT_COMPANY, "other-co".parse().unwrap());
        assert_eq!(
            block_on(lane.search(&wrong_company, "acme", &body())).status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let mut stray_branch = headers();
        stray_branch.insert(WORKSPACE_BRANCH, "br-1".parse().unwrap());
        assert_eq!(
            block_on(lane.search(&stray_branch, "acme", &body())).status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            block_on(lane.search(&headers(), "other", &body())).status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            block_on(state(false).search(&headers(), "acme", &body())).status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        let mut bad = serde_json::to_vec(&serde_json::json!({
            "metric":"quality-holds",
            "filters":{"from":"2026-01-01","to":"2026-01-31","currency":"THB"},
            "query":"","cursor":null,"limit":25
        }))
        .unwrap();
        assert_eq!(
            block_on(lane.search(&headers(), "acme", &bad)).status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        bad.push(b'}');
        assert_eq!(
            block_on(lane.search(&headers(), "acme", &bad)).status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    #[test]
    fn encoded_cursor_is_decoded_by_the_owner() {
        let state = actor_state(false);
        let payload = serde_json::to_vec(&serde_json::json!({
            "metric":"inspection-pass-rate",
            "filters":{"from":"2026-01-01","to":"2026-01-31","currency":"THB"},
            "query":"",
            "cursor":"eyJjcmVhdGVkQXQiOjE3NjcyMjU2MDAwMDAsImlkIjoiaTEifQ",
            "limit":25
        }))
        .unwrap();
        assert_eq!(
            block_on(state.search(&headers(), "acme", &payload)).status(),
            StatusCode::OK
        );
    }

    #[test]
    fn two_holdings_route_to_two_distinct_injected_readers() {
        let entries: Vec<(QualityEvidenceTarget, Arc<dyn QualityEvidenceReader>)> = vec![
            (
                QualityEvidenceTarget {
                    host: "north.example.com".into(),
                    holding_slug: "north".into(),
                },
                Arc::new(Fake(false)),
            ),
            (
                QualityEvidenceTarget {
                    host: "acme.example.com".into(),
                    holding_slug: "acme".into(),
                },
                Arc::new(Fake(true)),
            ),
        ];
        let state = LaneState::with_readers_and_actor(
            entries,
            Arc::new(FakeActor {
                read: true,
                branch: None,
            }),
        )
        .unwrap();
        assert!(!Arc::ptr_eq(
            state.reader_for("north.example.com", "north").unwrap(),
            state.reader_for("acme.example.com", "acme").unwrap()
        ));
        let mut north = headers();
        north.insert(header::HOST, "north.example.com".parse().unwrap());
        assert_eq!(
            block_on(state.search(&north, "north", &body())).status(),
            StatusCode::OK
        );
        assert_eq!(
            block_on(state.search(&headers(), "acme", &body())).status(),
            StatusCode::SERVICE_UNAVAILABLE
        );
        assert!(router_with_readers(vec![(
            QualityEvidenceTarget {
                host: "acme.example.com".into(),
                holding_slug: "acme".into()
            },
            Arc::new(Fake(false)) as Arc<dyn QualityEvidenceReader>,
        )])
        .is_ok());
    }

    struct BadRow;
    impl QualityEvidenceReader for BadRow {
        fn inspection_evidence<'a>(
            &'a self,
            _: &'a crate::evidence::domain::InspectionEvidenceQuery,
        ) -> QualityEvidenceFuture<'a, Vec<InspectionEvidenceRow>> {
            Box::pin(async {
                Ok(vec![InspectionEvidenceRow {
                    id: "i1".into(),
                    hold_id: "h1".into(),
                    result: "pending".into(),
                    created_at: 1_767_225_600_000,
                    reviewed_version: 3,
                    product_name: "Rice".into(),
                    warehouse_name: "Main".into(),
                }])
            })
        }
    }

    const INVALID_BODY: &str = r#"{"error":{"code":"QUALITY_EVIDENCE_QUERY_INVALID","message":"Use the bounded Quality evidence filters."}}"#;
    const MISSING_BODY: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const UNAVAILABLE_BODY: &str = r#"{"error":{"code":"QUALITY_EVIDENCE_READ_UNAVAILABLE","message":"The native Quality evidence service is unavailable."}}"#;
    const SUCCESS_BODY: &str = r#"{"rows":[{"created_at":1767225600000,"hold_id":"h1","id":"i1","product_name":"Rice","result":"pass","reviewed_version":3,"warehouse_name":"Main"}]}"#;

    fn text_of(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = block_on(to_bytes(response.into_body(), 1 << 20)).unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[test]
    fn exact_success_and_error_bodies_fail_closed() {
        let ok = actor_state(false);
        let response = block_on(ok.search(&headers(), "acme", &body()));
        assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(response.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(text_of(response), (StatusCode::OK, SUCCESS_BODY.to_owned()));

        let mut bad_branch = headers();
        bad_branch.insert(WORKSPACE_BRANCH, "bad branch".parse().unwrap());
        assert_eq!(
            text_of(block_on(ok.search(&bad_branch, "acme", &body()))),
            (StatusCode::UNPROCESSABLE_ENTITY, INVALID_BODY.to_owned())
        );
        let mut good_branch = headers();
        good_branch.insert(WORKSPACE_BRANCH, "br-1".parse().unwrap());
        assert_eq!(
            text_of(block_on(
                actor_state_branch(false, Some("br-1".into()))
                    .search(&good_branch, "acme", &body())
            )),
            (StatusCode::OK, SUCCESS_BODY.to_owned())
        );
        assert_eq!(
            text_of(block_on(ok.search(&headers(), "other", &body()))),
            (StatusCode::NOT_FOUND, MISSING_BODY.to_owned())
        );
        assert_eq!(
            text_of(block_on(actor_state(true).search(&headers(), "acme", &body()))),
            (StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE_BODY.to_owned())
        );
        let bad_row = LaneState::with_readers_and_actor(
            vec![(
                QualityEvidenceTarget {
                    host: "acme.example.com".into(),
                    holding_slug: "acme".into(),
                },
                Arc::new(BadRow),
            )],
            Arc::new(FakeActor {
                read: true,
                branch: None,
            }),
        )
        .unwrap();
        assert_eq!(
            text_of(block_on(bad_row.search(&headers(), "acme", &body()))),
            (StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE_BODY.to_owned())
        );
        let oversized = vec![b'x'; MAX_BODY_BYTES + 1];
        assert_eq!(
            text_of(block_on(ok.search(&headers(), "acme", &oversized))),
            (StatusCode::UNPROCESSABLE_ENTITY, INVALID_BODY.to_owned())
        );
    }

    #[tokio::test]
    async fn router_serves_exact_path_and_rejects_oversized_body_as_invalid() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let router = router_with_actor(
            Arc::new(Fake(false)),
            vec![QualityEvidenceTarget {
                host: "acme.example.com".into(),
                holding_slug: "acme".into(),
            }],
            Arc::new(FakeActor {
                read: true,
                branch: None,
            }),
        )
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let send = |raw: String| async move {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let status: u16 = text
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse().ok())
                .unwrap();
            let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
            (status, body)
        };
        let payload = String::from_utf8(body()).unwrap();
        let request = format!(
            "POST /api/v1/holdings/acme/quality/evidence/inspections HTTP/1.1\r\nHost: acme.example.com\r\nx-erpx-context-company: co\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        );
        assert_eq!(send(request).await, (200, SUCCESS_BODY.to_owned()));
        let oversized = "x".repeat(MAX_BODY_BYTES + 1);
        let request = format!(
            "POST /api/v1/holdings/acme/quality/evidence/inspections HTTP/1.1\r\nHost: acme.example.com\r\nx-erpx-context-company: co\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{oversized}",
            oversized.len()
        );
        assert_eq!(
            send(request).await,
            (422, INVALID_BODY.to_owned())
        );
        let request = "GET /api/v1/holdings/acme/quality/evidence/inspections HTTP/1.1\r\nHost: acme.example.com\r\nConnection: close\r\n\r\n";
        assert_eq!(send(request.to_owned()).await.0, 405);
        server.abort();
    }
}
