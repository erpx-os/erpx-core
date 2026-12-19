//! Owner-local HTTP ingress for the native Work summary read.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! paged-query parsing and business-error mapping, mirroring the retained
//! `work/summary/route.ts`. The Account session, current work authority,
//! snapshot/capability/preference reads and navigation destinations stay
//! composition responsibilities supplied through the backend trait —
//! exactly the port shape of the TS adapter `work-summary.ts`.
use crate::adapters::work_intake_review_http::query_param;
use crate::domain::navigation_wire::canonical_envelope;
use crate::domain::work_card_availability::WorkCapabilitiesFact;
use crate::domain::work_card_preferences::WorkCardPreferences;
use crate::domain::work_summary::{
    WorkDestinationFact, WorkPageQuery, assemble_work_summary, project_work_page,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type WorkSummaryHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct WorkSummaryHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Authorized actor facts the composition backend resolves for this
/// Holding (`requireWorkContext` parity): only the workspace base is
/// needed to assemble hrefs.
#[derive(Clone, Debug)]
pub struct WorkSummaryActorContext {
    pub workspace_base: String,
}

/// Rich snapshot facts from the native snapshot read plus flow
/// decoration, already merged by the owner snapshot assembly.
#[derive(Clone, Debug, Default)]
pub struct WorkSummarySnapshotFacts {
    pub items: Vec<Value>,
    pub unavailable_sources: Vec<String>,
}

/// Composition owns the Account session, current work role, the Holding
/// snapshot/capability/preference reads and the navigation catalogue.
pub trait WorkSummaryBackend: Send + Sync {
    fn actor_context<'a>(
        &'a self,
        request: WorkSummaryHttpRequest<'a>,
    ) -> WorkSummaryHttpFuture<'a, WorkSummaryActorContext>;
    fn snapshot<'a>(
        &'a self,
        request: WorkSummaryHttpRequest<'a>,
        context: &'a WorkSummaryActorContext,
    ) -> WorkSummaryHttpFuture<'a, WorkSummarySnapshotFacts>;
    fn capabilities<'a>(
        &'a self,
        request: WorkSummaryHttpRequest<'a>,
        context: &'a WorkSummaryActorContext,
    ) -> WorkSummaryHttpFuture<'a, WorkCapabilitiesFact>;
    /// The Expense purchase gate (`expenseWorkCreationAvailable`).
    fn expense_creation_allowed<'a>(
        &'a self,
        request: WorkSummaryHttpRequest<'a>,
        context: &'a WorkSummaryActorContext,
    ) -> WorkSummaryHttpFuture<'a, bool>;
    fn preferences<'a>(
        &'a self,
        request: WorkSummaryHttpRequest<'a>,
        context: &'a WorkSummaryActorContext,
    ) -> WorkSummaryHttpFuture<'a, Result<WorkCardPreferences, BusinessError>>;
    fn destinations<'a>(
        &'a self,
        request: WorkSummaryHttpRequest<'a>,
        context: &'a WorkSummaryActorContext,
    ) -> WorkSummaryHttpFuture<'a, Vec<WorkDestinationFact>>;
    fn now_millis(&self) -> i64;
}

pub struct WorkSummaryHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn WorkSummaryBackend>,
}

pub struct WorkSummaryHttpState {
    targets: BTreeMap<(String, String), WorkSummaryHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn input() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Use the current Work route.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(input());
    }
    first
        .map(|value| value.to_str().map_err(|_| input()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    if !matches!(scheme, "https" | "http") || authority.is_empty() || authority.chars().count() > 255 {
        return false;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if host.is_empty()
        || host.chars().count() > 253
        || host.starts_with('.')
        || host.ends_with('.')
        || !host.split('.').all(|label| {
            !label.is_empty()
                && label.chars().count() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
    {
        return false;
    }
    match port {
        None => true,
        Some(port) => {
            !port.is_empty()
                && port.chars().count() <= 5
                && port.bytes().all(|byte| byte.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|value| value > 0)
        }
    }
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
        serde_json::json!({"error": {"code": error.code, "message": error.message}}),
    )
}

impl WorkSummaryHttpState {
    pub fn new(targets: Vec<WorkSummaryHttpTarget>) -> Result<Self, BusinessError> {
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
                || !valid_origin(&target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "WORK_SUMMARY_HTTP_CONFIGURATION_INVALID",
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
    ) -> Result<&'a WorkSummaryHttpTarget, BusinessError> {
        let host = unique_header(headers, "host")?.ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(target)
    }

    pub async fn read(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self.read_inner(headers, holding_slug, query).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn read_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Result<Response, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        let request = || WorkSummaryHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
        };
        let context = target.backend.actor_context(request()).await?;
        let snapshot = target.backend.snapshot(request(), &context).await?;
        let capabilities = target.backend.capabilities(request(), &context).await?;
        let expense_allowed = target
            .backend
            .expense_creation_allowed(request(), &context)
            .await?;
        let preferences = match target.backend.preferences(request(), &context).await {
            Ok(Ok(saved)) => Ok(saved),
            _ => Err(()),
        };
        let destinations = target.backend.destinations(request(), &context).await?;
        let summary = assemble_work_summary(crate::domain::work_summary::WorkSummaryAssembly {
            workspace_base: context.workspace_base,
            items: snapshot.items,
            unavailable_sources: snapshot.unavailable_sources,
            capabilities,
            expense_allowed,
            preferences,
            destinations,
            now: target.backend.now_millis(),
        });
        let data = if query_param(query, "paged").as_deref() == Some("1") {
            let param = |name: &str, default: &str| {
                query_param(query, name).unwrap_or_else(|| default.to_owned())
            };
            let offset = query_param(query, "offset")
                .and_then(|value| value.parse::<i64>().ok())
                .unwrap_or(0);
            project_work_page(
                summary,
                &WorkPageQuery {
                    view: param("view", "actions"),
                    queue: param("queue", "todo"),
                    kind: param("type", "all"),
                    q: param("q", ""),
                    responsibility: param("responsibility", "all"),
                    offset,
                    tracking: param("tracking", "all"),
                },
            )
        } else {
            summary
        };
        Ok(json_response(StatusCode::OK, canonical_envelope(data)))
    }
}

async fn read_handler(
    State(state): State<Arc<WorkSummaryHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    state
        .read(request.headers(), &holding_slug, query.as_deref())
        .await
}

pub fn work_summary_router(targets: Vec<WorkSummaryHttpTarget>) -> Result<Router, BusinessError> {
    let state = Arc::new(WorkSummaryHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/work/summary",
            get(read_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl WorkSummaryBackend for Fake {
        fn actor_context<'a>(
            &'a self,
            request: WorkSummaryHttpRequest<'a>,
        ) -> WorkSummaryHttpFuture<'a, WorkSummaryActorContext> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("actor:{}:{}", request.host, request.holding_slug));
                Ok(WorkSummaryActorContext {
                    workspace_base: "/holdings/acme".into(),
                })
            })
        }
        fn snapshot<'a>(
            &'a self,
            _: WorkSummaryHttpRequest<'a>,
            _: &'a WorkSummaryActorContext,
        ) -> WorkSummaryHttpFuture<'a, WorkSummarySnapshotFacts> {
            Box::pin(async move {
                Ok(WorkSummarySnapshotFacts {
                    items: vec![json!({
                        "id": "e1", "type": "expense", "title": "Lunch",
                        "detail": "Team lunch", "href": "/holdings/acme/expenses/e1",
                        "status": "open", "updatedAt": 5, "queue": "todo",
                        "relationships": ["approval"],
                    })],
                    unavailable_sources: Vec::new(),
                })
            })
        }
        fn capabilities<'a>(
            &'a self,
            _: WorkSummaryHttpRequest<'a>,
            _: &'a WorkSummaryActorContext,
        ) -> WorkSummaryHttpFuture<'a, WorkCapabilitiesFact> {
            Box::pin(async move {
                Ok(WorkCapabilitiesFact {
                    creation: vec!["expense".into(), "task".into()],
                    team_queue: false,
                    roster_access: false,
                    unavailable: Vec::new(),
                })
            })
        }
        fn expense_creation_allowed<'a>(
            &'a self,
            _: WorkSummaryHttpRequest<'a>,
            _: &'a WorkSummaryActorContext,
        ) -> WorkSummaryHttpFuture<'a, bool> {
            Box::pin(async move { Ok(true) })
        }
        fn preferences<'a>(
            &'a self,
            _: WorkSummaryHttpRequest<'a>,
            _: &'a WorkSummaryActorContext,
        ) -> WorkSummaryHttpFuture<'a, Result<WorkCardPreferences, BusinessError>> {
            Box::pin(async move {
                Ok(Ok(WorkCardPreferences {
                    pinned_ids: None,
                    version: 2,
                }))
            })
        }
        fn destinations<'a>(
            &'a self,
            _: WorkSummaryHttpRequest<'a>,
            _: &'a WorkSummaryActorContext,
        ) -> WorkSummaryHttpFuture<'a, Vec<WorkDestinationFact>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn now_millis(&self) -> i64 {
            123_456
        }
    }

    fn state() -> (WorkSummaryHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
        });
        let state = WorkSummaryHttpState::new(vec![WorkSummaryHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        (state, fake)
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn headers(origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        headers
    }

    #[test]
    fn summary_returns_the_retained_envelope() {
        let (state, fake) = state();
        let response = block_on(state.read(
            &headers(Some("http://127.0.0.1:3102")),
            "acme",
            None,
        ));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["actor:holding.erpxbrowser.test:3102:acme"]
        );
        let cache = response.headers().get("cache-control").unwrap();
        assert_eq!(cache, "private, no-store");
    }

    #[test]
    fn rejects_wrong_origin_and_unknown_holding() {
        let (state, _) = state();
        assert_eq!(
            block_on(state.read(&headers(Some("https://evil.test")), "acme", None)).status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            block_on(state.read(&headers(Some("http://127.0.0.1:3102")), "other", None)).status(),
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn router_rejects_duplicate_targets() {
        let backend: Arc<dyn WorkSummaryBackend> = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
        });
        let target = || WorkSummaryHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: backend.clone(),
        };
        assert!(work_summary_router(vec![target()]).is_ok());
        assert!(work_summary_router(vec![target(), target()]).is_err());
    }
}
