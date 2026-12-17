//! Owner-local HTTP ingress for the native Work intake and Work review
//! GET reads.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! query validation and business-error mapping, mirroring the retained
//! Next routes. The Account session, current Work authority
//! (`requireWorkContext`), the workspace base, the capability probes
//! and the owner detail ports (expense, leave, task, request and flow
//! reads) stay composition responsibilities supplied through the
//! backend trait — exactly the port shape of the TS adapters
//! `work-review.ts` and `work/intake/route.ts`. The people reads and
//! the expense-options SQL are implemented over PostgreSQL in
//! `work_intake_review_postgres`.
use crate::domain::navigation_wire::canonical_envelope;
use crate::domain::work_intake_review::{
    ExpenseDetailFact, FlowFact, IntakeBranch, LeaveDetailFact, RequestDetailFact, RoutePersonFact,
    TaskDetailFact, WorkReviewFuture, WorkReviewPorts, WorkforcePresentationFacts,
    assemble_work_review, intake_branch, intake_expense_data, intake_leave_data,
    intake_request_data, validate_review_source, workforce_presentation_context,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

pub struct WorkIntakeReviewHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Authorized actor facts the composition backend resolves from the
/// Account session for this Holding (`requireWorkContext` parity).
#[derive(Clone, Debug)]
pub struct WorkIntakeReviewActorContext {
    /// `workspaceBase(publicScope(actor))` for the authorized scope.
    pub workspace_base: String,
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    /// Fields hashed into the leave intake `workContext`.
    pub workforce: WorkforcePresentationFacts,
}

/// Composition owns the Account session, current work role, capability
/// probes, the serializable Holding unit and the owner detail reads.
pub trait WorkIntakeReviewBackend: Send + Sync {
    fn actor_context<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
    ) -> WorkReviewFuture<'a, WorkIntakeReviewActorContext>;
    fn creation_kinds<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        context: &'a WorkIntakeReviewActorContext,
    ) -> WorkReviewFuture<'a, Vec<String>>;
    fn expense_options<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        context: &'a WorkIntakeReviewActorContext,
    ) -> WorkReviewFuture<'a, Value>;
    fn leave_summary<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        context: &'a WorkIntakeReviewActorContext,
    ) -> WorkReviewFuture<'a, Value>;
    fn request_page_options<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        context: &'a WorkIntakeReviewActorContext,
    ) -> WorkReviewFuture<'a, Value>;
    fn expense_detail<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        context: &'a WorkIntakeReviewActorContext,
        id: &'a str,
    ) -> WorkReviewFuture<'a, ExpenseDetailFact>;
    fn leave_detail<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        context: &'a WorkIntakeReviewActorContext,
        id: &'a str,
    ) -> WorkReviewFuture<'a, LeaveDetailFact>;
    fn leave_evidence<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        context: &'a WorkIntakeReviewActorContext,
        id: &'a str,
    ) -> WorkReviewFuture<'a, Vec<crate::domain::work_intake_review::AttachmentFact>>;
    fn task_detail<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        context: &'a WorkIntakeReviewActorContext,
        id: &'a str,
    ) -> WorkReviewFuture<'a, TaskDetailFact>;
    fn request_detail<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        context: &'a WorkIntakeReviewActorContext,
        id: &'a str,
    ) -> WorkReviewFuture<'a, RequestDetailFact>;
    fn flow<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        context: &'a WorkIntakeReviewActorContext,
        flow_kind: &'a str,
        id: &'a str,
    ) -> WorkReviewFuture<'a, FlowFact>;
    fn route_people<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        context: &'a WorkIntakeReviewActorContext,
        company_id: &'a str,
        user_ids: &'a [String],
    ) -> WorkReviewFuture<'a, Vec<RoutePersonFact>>;
    fn requester<'a>(
        &'a self,
        request: WorkIntakeReviewHttpRequest<'a>,
        context: &'a WorkIntakeReviewActorContext,
        company_id: &'a str,
        user_id: &'a str,
    ) -> WorkReviewFuture<'a, Option<String>>;
}

pub struct WorkIntakeReviewHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn WorkIntakeReviewBackend>,
}

pub struct WorkIntakeReviewHttpState {
    targets: BTreeMap<(String, String), WorkIntakeReviewHttpTarget>,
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

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Use the current Work route.",
        ));
    }
    first
        .map(|value| {
            value.to_str().map_err(|_| {
                BusinessError::invalid("VALIDATION_FAILED", "Use the current Work route.")
            })
        })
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

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| -> Option<u8> {
                    match b {
                        b'0'..=b'9' => Some(b - b'0'),
                        b'a'..=b'f' => Some(b - b'a' + 10),
                        b'A'..=b'F' => Some(b - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    (Some(hi), Some(lo)) => {
                        out.push(hi * 16 + lo);
                        i += 3;
                    }
                    _ => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// First value of a query parameter, mirroring `URLSearchParams.get`.
pub fn query_param(query: Option<&str>, name: &str) -> Option<String> {
    let query = query?;
    for pair in query.split('&') {
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        if percent_decode(key) == name {
            return Some(percent_decode(value));
        }
    }
    None
}

/// Adapts the HTTP backend to the domain `WorkReviewPorts` shape.
struct BackendPorts<'x, B: WorkIntakeReviewBackend + ?Sized> {
    backend: &'x B,
    request: WorkIntakeReviewHttpRequest<'x>,
    context: &'x WorkIntakeReviewActorContext,
}

impl<B: WorkIntakeReviewBackend + ?Sized> WorkReviewPorts for BackendPorts<'_, B> {
    fn expense<'a>(&'a self, id: &'a str) -> WorkReviewFuture<'a, ExpenseDetailFact> {
        self.backend
            .expense_detail(self.request_copy(), self.context, id)
    }
    fn leave<'a>(&'a self, id: &'a str) -> WorkReviewFuture<'a, LeaveDetailFact> {
        self.backend
            .leave_detail(self.request_copy(), self.context, id)
    }
    fn leave_evidence<'a>(
        &'a self,
        id: &'a str,
    ) -> WorkReviewFuture<'a, Vec<crate::domain::work_intake_review::AttachmentFact>> {
        self.backend
            .leave_evidence(self.request_copy(), self.context, id)
    }
    fn task<'a>(&'a self, id: &'a str) -> WorkReviewFuture<'a, TaskDetailFact> {
        self.backend
            .task_detail(self.request_copy(), self.context, id)
    }
    fn request<'a>(&'a self, id: &'a str) -> WorkReviewFuture<'a, RequestDetailFact> {
        self.backend
            .request_detail(self.request_copy(), self.context, id)
    }
    fn flow<'a>(&'a self, flow_kind: &'a str, id: &'a str) -> WorkReviewFuture<'a, FlowFact> {
        self.backend
            .flow(self.request_copy(), self.context, flow_kind, id)
    }
    fn route_people<'a>(
        &'a self,
        company_id: &'a str,
        user_ids: &'a [String],
    ) -> WorkReviewFuture<'a, Vec<RoutePersonFact>> {
        self.backend
            .route_people(self.request_copy(), self.context, company_id, user_ids)
    }
    fn requester<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> WorkReviewFuture<'a, Option<String>> {
        self.backend
            .requester(self.request_copy(), self.context, company_id, user_id)
    }
}

impl<B: WorkIntakeReviewBackend + ?Sized> BackendPorts<'_, B> {
    fn request_copy(&self) -> WorkIntakeReviewHttpRequest<'_> {
        WorkIntakeReviewHttpRequest {
            host: self.request.host,
            holding_slug: self.request.holding_slug,
            headers: self.request.headers,
        }
    }
}

impl WorkIntakeReviewHttpState {
    pub fn new(targets: Vec<WorkIntakeReviewHttpTarget>) -> Result<Self, BusinessError> {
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
                    "WORK_INTAKE_REVIEW_HTTP_CONFIGURATION_INVALID",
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
    ) -> Result<&'a WorkIntakeReviewHttpTarget, BusinessError> {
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

    fn http_request<'a>(
        target: &'a WorkIntakeReviewHttpTarget,
        headers: &'a HeaderMap,
    ) -> WorkIntakeReviewHttpRequest<'a> {
        WorkIntakeReviewHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
        }
    }

    pub async fn read_intake(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self.read_intake_inner(headers, holding_slug, query).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn read_intake_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Result<Response, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        let request = Self::http_request(target, headers);
        let kind = query_param(query, "kind");
        let context = target.backend.actor_context(request).await?;
        let request = Self::http_request(target, headers);
        let creation = target.backend.creation_kinds(request, &context).await?;
        let (branch, kind) = intake_branch(&creation, kind.as_deref())?;
        let request = Self::http_request(target, headers);
        let data = match branch {
            IntakeBranch::Expense => {
                let options = target.backend.expense_options(request, &context).await?;
                intake_expense_data(&kind, options)
            }
            IntakeBranch::Leave => {
                let summary = target.backend.leave_summary(request, &context).await?;
                intake_leave_data(
                    &kind,
                    summary,
                    workforce_presentation_context(&context.workforce),
                    &context.company_id,
                    &context.user_id,
                    &context.assignment_id,
                )
            }
            IntakeBranch::RequestPage => {
                let options = target
                    .backend
                    .request_page_options(request, &context)
                    .await?;
                intake_request_data(&kind, options)
            }
        };
        Ok(json_response(StatusCode::OK, canonical_envelope(data)))
    }

    pub async fn read_review(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self.read_review_inner(headers, holding_slug, query).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn read_review_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Result<Response, BusinessError> {
        // Source validation precedes actor resolution, as in the route.
        let kind_param = query_param(query, "kind");
        let id_param = query_param(query, "id");
        let (kind, id) = validate_review_source(kind_param.as_deref(), id_param.as_deref())?;
        let target = self.target(headers, holding_slug)?;
        let request = Self::http_request(target, headers);
        let context = target.backend.actor_context(request).await?;
        let ports = BackendPorts {
            backend: target.backend.as_ref(),
            request: Self::http_request(target, headers),
            context: &context,
        };
        let data = assemble_work_review(
            &ports,
            &context.workspace_base,
            &context.company_id,
            kind,
            &id,
        )
        .await?;
        Ok(json_response(StatusCode::OK, canonical_envelope(data)))
    }
}

async fn intake_handler(
    State(state): State<Arc<WorkIntakeReviewHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    state
        .read_intake(request.headers(), &holding_slug, query.as_deref())
        .await
}

async fn review_handler(
    State(state): State<Arc<WorkIntakeReviewHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    state
        .read_review(request.headers(), &holding_slug, query.as_deref())
        .await
}

pub fn work_intake_review_router(
    targets: Vec<WorkIntakeReviewHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(WorkIntakeReviewHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/work/intake",
            get(intake_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/work/review",
            get(review_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::work_intake_review::{
        AttachmentFact, ExpenseDetailFact, FlowFact, FlowStepFact,
    };
    use erpx_platform_runtime_server::public::http_support::body;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        seen: Mutex<Vec<String>>,
    }

    fn context() -> WorkIntakeReviewActorContext {
        WorkIntakeReviewActorContext {
            workspace_base: "/holdings/acme".into(),
            company_id: "c1".into(),
            user_id: "u1".into(),
            assignment_id: "a1".into(),
            workforce: WorkforcePresentationFacts {
                holding_id: "h1".into(),
                company_id: "c1".into(),
                user_id: "u1".into(),
                assignment_id: "a1".into(),
                role: "staff".into(),
                ..Default::default()
            },
        }
    }

    impl WorkIntakeReviewBackend for FakeBackend {
        fn actor_context<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
        ) -> WorkReviewFuture<'a, WorkIntakeReviewActorContext> {
            Box::pin(async move {
                self.seen.lock().unwrap().push("actor".into());
                Ok(context())
            })
        }
        fn creation_kinds<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
            _context: &'a WorkIntakeReviewActorContext,
        ) -> WorkReviewFuture<'a, Vec<String>> {
            Box::pin(async move {
                Ok(vec![
                    "expense".into(),
                    "leave".into(),
                    "purchase_request".into(),
                    "equipment_request".into(),
                ])
            })
        }
        fn expense_options<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
            _context: &'a WorkIntakeReviewActorContext,
        ) -> WorkReviewFuture<'a, Value> {
            Box::pin(async move { Ok(json!({"people": [], "selfUserId": "u1"})) })
        }
        fn leave_summary<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
            _context: &'a WorkIntakeReviewActorContext,
        ) -> WorkReviewFuture<'a, Value> {
            Box::pin(async move { Ok(json!({"balances": []})) })
        }
        fn request_page_options<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
            _context: &'a WorkIntakeReviewActorContext,
        ) -> WorkReviewFuture<'a, Value> {
            Box::pin(async move { Ok(json!({"nodes": [], "currency": "THB"})) })
        }
        fn expense_detail<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
            _context: &'a WorkIntakeReviewActorContext,
            _id: &'a str,
        ) -> WorkReviewFuture<'a, ExpenseDetailFact> {
            Box::pin(async move {
                Ok(ExpenseDetailFact {
                    merchant: Some("Cafe".into()),
                    status: "pending".into(),
                    version: 1,
                    currency: "THB".into(),
                    amount_minor: 500,
                    workflow_stage: "review".into(),
                    attachments: vec![AttachmentFact {
                        id: "f1".into(),
                        original_name: "receipt.pdf".into(),
                        media_type: Some("application/pdf".into()),
                        bytes: 9,
                        ..Default::default()
                    }],
                    permitted_actions: vec!["approve".into()],
                    ..Default::default()
                })
            })
        }
        fn leave_detail<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
            _context: &'a WorkIntakeReviewActorContext,
            _id: &'a str,
        ) -> WorkReviewFuture<'a, LeaveDetailFact> {
            Box::pin(async move { Ok(LeaveDetailFact::default()) })
        }
        fn leave_evidence<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
            _context: &'a WorkIntakeReviewActorContext,
            _id: &'a str,
        ) -> WorkReviewFuture<'a, Vec<AttachmentFact>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn task_detail<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
            _context: &'a WorkIntakeReviewActorContext,
            _id: &'a str,
        ) -> WorkReviewFuture<'a, TaskDetailFact> {
            Box::pin(async move { Ok(TaskDetailFact::default()) })
        }
        fn request_detail<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
            _context: &'a WorkIntakeReviewActorContext,
            _id: &'a str,
        ) -> WorkReviewFuture<'a, RequestDetailFact> {
            Box::pin(async move { Ok(RequestDetailFact::default()) })
        }
        fn flow<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
            _context: &'a WorkIntakeReviewActorContext,
            _kind: &'a str,
            _id: &'a str,
        ) -> WorkReviewFuture<'a, FlowFact> {
            Box::pin(async move {
                Ok(FlowFact {
                    record_version: 1,
                    steps: vec![FlowStepFact {
                        action: "Review".into(),
                        primary_name: Some("Pat".into()),
                        team_name: "Ops".into(),
                        status: "current".into(),
                    }],
                    current_action: Some("Review".into()),
                    next: None,
                })
            })
        }
        fn route_people<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
            _context: &'a WorkIntakeReviewActorContext,
            _company: &'a str,
            _ids: &'a [String],
        ) -> WorkReviewFuture<'a, Vec<RoutePersonFact>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn requester<'a>(
            &'a self,
            _request: WorkIntakeReviewHttpRequest<'a>,
            _context: &'a WorkIntakeReviewActorContext,
            _company: &'a str,
            _user: &'a str,
        ) -> WorkReviewFuture<'a, Option<String>> {
            Box::pin(async move { Ok(None) })
        }
    }

    fn state() -> (WorkIntakeReviewHttpState, Arc<FakeBackend>) {
        let fake = Arc::new(FakeBackend::default());
        let state = WorkIntakeReviewHttpState::new(vec![WorkIntakeReviewHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        (state, fake)
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            "host",
            HeaderValue::from_static("holding.erpxbrowser.test:3102"),
        );
        headers.insert("origin", HeaderValue::from_static("http://127.0.0.1:3102"));
        headers
    }

    async fn body_json(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn intake_expense_and_leave_branches_match_the_route() {
        let (state, _fake) = state();
        let (status, value) = body_json(
            state
                .read_intake(&headers(), "acme", Some("kind=expense"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["kind"], "expense");
        assert_eq!(value["data"]["options"]["selfUserId"], "u1");

        let (status, value) = body_json(
            state
                .read_intake(&headers(), "acme", Some("kind=leave"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["companyId"], "c1");
        assert_eq!(value["data"]["userId"], "u1");
        assert_eq!(value["data"]["assignmentId"], "a1");
        assert!(
            value["data"]["workContext"]
                .as_str()
                .is_some_and(|text| text.chars().count() == 64)
        );

        let (status, value) = body_json(
            state
                .read_intake(&headers(), "acme", Some("kind=purchase_request"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["options"]["currency"], "THB");
    }

    #[tokio::test]
    async fn intake_gate_errors_match_the_route() {
        let (state, _fake) = state();
        let (status, value) = body_json(
            state
                .read_intake(&headers(), "acme", Some("kind=task"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "INTAKE_FORBIDDEN");

        let (status, value) = body_json(
            state
                .read_intake(&headers(), "acme", Some("kind=equipment_request"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "INTAKE_KIND");

        let (status, value) = body_json(state.read_intake(&headers(), "acme", None).await).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "INTAKE_FORBIDDEN");
    }

    #[tokio::test]
    async fn review_validates_source_before_actor_resolution() {
        let (state, fake) = state();
        let (status, value) = body_json(
            state
                .read_review(&headers(), "acme", Some("kind=expense"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "REVIEW_SOURCE_INVALID");
        assert!(fake.seen.lock().unwrap().is_empty());

        let (status, value) = body_json(
            state
                .read_review(&headers(), "acme", Some("kind=expense&id=e1"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["title"], "Cafe");
        assert_eq!(
            value["data"]["source"]["href"],
            "/holdings/acme/finance/documents/expenses/e1/overview"
        );
        assert_eq!(
            value["data"]["evidence"][0]["href"],
            "/holdings/acme/finance/documents/expenses/e1/overview#attachments"
        );
        assert_eq!(
            value["data"]["evidence"][0]["contentHref"],
            "/api/v1/holdings/acme/attachments/f1/content"
        );
        assert_eq!(value["data"]["permittedActions"], json!(["approve"]));
    }

    #[test]
    fn query_param_takes_the_first_decoded_value() {
        assert_eq!(
            query_param(Some("kind=expense&kind=leave&id=a%20b+c"), "kind"),
            Some("expense".into())
        );
        assert_eq!(query_param(Some("id=a%20b+c"), "id"), Some("a b c".into()));
        assert_eq!(query_param(None, "kind"), None);
    }

    #[test]
    fn router_rejects_duplicate_targets() {
        let backend: Arc<dyn WorkIntakeReviewBackend> = Arc::new(FakeBackend::default());
        let target = || WorkIntakeReviewHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: backend.clone(),
        };
        assert!(work_intake_review_router(vec![target()]).is_ok());
        assert!(work_intake_review_router(vec![target(), target()]).is_err());
    }
}
