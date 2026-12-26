//! Owner-local HTTP ingress for the native Billing workspace and cost-review
//! commands.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! Idempotency-Key, bounded exact JSON input and business-error mapping. The
//! normal Account/Platform session, current Holding authority and serializable
//! Control owner unit remain composition responsibilities supplied through the
//! backend trait. This module never mints a session, actor or Holding scope.
use crate::domain::command::{
    BillingCostCommand, CompleteCostReview, DeleteCost, RecordCost, request_invalid, source_invalid,
};
use crate::domain::workspace::BillingWorkspace;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, get, header, post, serde_json,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, HoldingId, RecordId,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type BillingHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BillingWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub platform_customer: Option<HoldingId>,
}

pub struct BillingCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: BillingCostCommand,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingHttpResponse {
    /// Exact Billing workspace or `{ok:true}` command receipt.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

impl BillingHttpResponse {
    pub fn value(self) -> Value {
        json!({ "data": self.data, "context": self.context })
    }
}

/// Composition-owned Account/Platform session, authority and Control unit.
pub trait BillingHttpBackend: Send + Sync {
    fn workspace<'a>(
        &'a self,
        request: BillingWorkspaceHttpRequest<'a>,
    ) -> BillingHttpFuture<'a, BillingHttpResponse>;

    fn command<'a>(
        &'a self,
        request: BillingCommandHttpRequest<'a>,
    ) -> BillingHttpFuture<'a, BillingHttpResponse>;
}

pub struct BillingHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn BillingHttpBackend>,
}

pub struct BillingHttpState {
    targets: BTreeMap<(String, String, String), BillingHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingHttpTarget,
    host: &'a str,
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

fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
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
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}

fn record_id(value: &str) -> Result<RecordId, BusinessError> {
    RecordId::new(value).map_err(|_| request_invalid())
}

fn holding(value: &str) -> Result<HoldingId, BusinessError> {
    HoldingId::new(value).map_err(|_| request_invalid())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RecordCostBody {
    version: i64,
    reason: String,
    period_id: String,
    cost_id: Option<String>,
    category: String,
    amount_satang: i64,
    service_start: i64,
    service_end: i64,
    note: String,
    #[serde(default)]
    simulated: bool,
    evidence_id: Option<String>,
    original_invoice_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeleteCostBody {
    version: i64,
    reason: String,
    cost_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CompleteCostReviewBody {
    version: i64,
    reason: String,
    period_id: String,
    complete: bool,
}

fn record_cost(key: &str, body: RecordCostBody) -> Result<BillingCostCommand, BusinessError> {
    Ok(BillingCostCommand::Record(RecordCost {
        key: CommandKey::new(key)?,
        expected_version: body.version,
        reason: body.reason,
        period_id: record_id(&body.period_id)?,
        cost_id: body.cost_id.as_deref().map(record_id).transpose()?,
        category: body.category,
        amount_satang: body.amount_satang,
        service_start: body.service_start,
        service_end: body.service_end,
        note: body.note,
        simulated: body.simulated,
        evidence_id: body.evidence_id.as_deref().map(record_id).transpose()?,
        original_invoice_id: body
            .original_invoice_id
            .as_deref()
            .map(record_id)
            .transpose()?,
    }))
}

fn delete_cost(key: &str, body: DeleteCostBody) -> Result<BillingCostCommand, BusinessError> {
    Ok(BillingCostCommand::Delete(DeleteCost {
        key: CommandKey::new(key)?,
        expected_version: body.version,
        reason: body.reason,
        cost_id: record_id(&body.cost_id)?,
    }))
}

fn complete_cost_review(
    key: &str,
    body: CompleteCostReviewBody,
) -> Result<BillingCostCommand, BusinessError> {
    Ok(BillingCostCommand::Complete(CompleteCostReview {
        key: CommandKey::new(key)?,
        expected_version: body.version,
        reason: body.reason,
        period_id: record_id(&body.period_id)?,
        complete: body.complete,
    }))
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
        json!({"error": {"code": error.code, "message": error.message}}),
    )
}

impl BillingHttpState {
    pub fn new(targets: Vec<BillingHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.company_id.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || configured
                    .insert(
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.company_id.clone(),
                        ),
                        target,
                    )
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "BILLING_HTTP_CONFIGURATION_INVALID",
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
        require_origin: bool,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let requested = unique_header(headers, "x-erpx-context-company")?;
        let selected = requested.and_then(|company| {
            self.targets.get(&(
                host.to_owned(),
                holding_slug.to_owned(),
                company.to_owned(),
            ))
        });
        let target = match selected {
            Some(target) => target,
            None => {
                let mut candidates = self
                    .targets
                    .iter()
                    .filter(|((h, s, _), _)| h == host && s == holding_slug);
                let (_, target) = candidates.next().ok_or_else(missing)?;
                if candidates.next().is_some() {
                    return Err(if requested.is_some() {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_CONTEXT_CHANGED",
                            "Your work role changed. Reload and review before submitting.",
                        )
                    } else {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_COMPANY_REQUIRED",
                            "Select the Company before reading this Holding workspace.",
                        )
                    });
                }
                target
            }
        };
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin)
            || (require_origin && origin.is_none())
        {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    fn content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
        let content_type = unique_header(headers, "content-type")?
            .ok_or_else(request_invalid)?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(request_invalid());
        }
        Ok(())
    }

    fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(command_key_required)?;
        CommandKey::new(key)
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self.workspace_inner(headers, holding_slug, query).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn workspace_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Result<Response, BusinessError> {
        let platform_customer = match query {
            None => None,
            Some(query) if holding_slug == "erpx" => {
                let id = query
                    .strip_prefix("holdingId=")
                    .ok_or_else(request_invalid)?;
                if id.is_empty()
                    || id.chars().count() > 64
                    || !id.bytes().all(|byte| {
                        byte.is_ascii_lowercase()
                            || byte.is_ascii_digit()
                            || matches!(byte, b'_' | b'-')
                    })
                {
                    return Err(request_invalid());
                }
                Some(holding(id)?)
            }
            Some(_) => return Err(request_invalid()),
        };
        let target = self.target(headers, holding_slug, false)?;
        let response = target
            .target
            .backend
            .workspace(BillingWorkspaceHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                platform_customer,
            })
            .await?;
        let data: BillingWorkspace =
            serde_json::from_value(response.data).map_err(|_| source_invalid())?;
        if !data.sandbox || data.now < 0 {
            return Err(source_invalid());
        }
        Ok(json_response(
            StatusCode::OK,
            json!({"data": data, "context": response.context}),
        ))
    }

    pub async fn record_cost(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .command(headers, holding_slug, query, body, CommandBody::Record)
            .await
        {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    pub async fn delete_cost(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .command(headers, holding_slug, query, body, CommandBody::Delete)
            .await
        {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    pub async fn complete_costs(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .command(headers, holding_slug, query, body, CommandBody::Complete)
            .await
        {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn command(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
        kind: CommandBody,
    ) -> Result<Response, BusinessError> {
        if query.is_some() {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug, true)?;
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let command = match kind {
            CommandBody::Record => record_cost(
                key.as_str(),
                serde_json::from_slice::<RecordCostBody>(body).map_err(|_| request_invalid())?,
            )?,
            CommandBody::Delete => delete_cost(
                key.as_str(),
                serde_json::from_slice::<DeleteCostBody>(body).map_err(|_| request_invalid())?,
            )?,
            CommandBody::Complete => complete_cost_review(
                key.as_str(),
                serde_json::from_slice::<CompleteCostReviewBody>(body)
                    .map_err(|_| request_invalid())?,
            )?,
        };
        // Validate the exact request and current Holding identifier before the
        // backend sees it. The application repeats the policy in its own unit.
        command.validate()?;
        let _ = holding(target.target.holding_slug.as_str())?;
        let response = target
            .target
            .backend
            .command(BillingCommandHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                command,
                headers,
            })
            .await?;
        if response.data != json!({"ok": true}) {
            return Err(source_invalid());
        }
        Ok(json_response(
            StatusCode::OK,
            json!({"data": {"ok": true}, "context": response.context}),
        ))
    }
}

#[derive(Clone, Copy)]
enum CommandBody {
    Record,
    Delete,
    Complete,
}

async fn workspace_handler(
    State(state): State<Arc<BillingHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    state
        .workspace(request.headers(), &holding_slug, query.as_deref())
        .await
}

async fn command_handler(
    state: Arc<BillingHttpState>,
    holding_slug: String,
    request: Request,
    kind: CommandBody,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    match kind {
        CommandBody::Record => {
            state
                .record_cost(&headers, &holding_slug, query.as_deref(), &body)
                .await
        }
        CommandBody::Delete => {
            state
                .delete_cost(&headers, &holding_slug, query.as_deref(), &body)
                .await
        }
        CommandBody::Complete => {
            state
                .complete_costs(&headers, &holding_slug, query.as_deref(), &body)
                .await
        }
    }
}

async fn record_handler(
    State(state): State<Arc<BillingHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    command_handler(state, holding_slug, request, CommandBody::Record).await
}

async fn delete_handler(
    State(state): State<Arc<BillingHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    command_handler(state, holding_slug, request, CommandBody::Delete).await
}

async fn complete_handler(
    State(state): State<Arc<BillingHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    command_handler(state, holding_slug, request, CommandBody::Complete).await
}

pub fn billing_router(targets: Vec<BillingHttpTarget>) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing",
            get(workspace_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/costs/record",
            post(record_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/costs/delete",
            post(delete_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/costs/complete",
            post(complete_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        workspace_data: Value,
        workspace_error: Option<BusinessError>,
        command_data: Value,
        command_error: Option<BusinessError>,
    }

    fn workspace_data() -> Value {
        json!({
            "sandbox": true,
            "now": 123,
            "account": null,
            "enrollment": null,
            "plans": [],
            "periods": [],
            "costs": [],
            "invoices": [],
            "audit": [],
            "jobs": [],
            "legacy": null
        })
    }

    impl Fake {
        fn ok() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                workspace_data: workspace_data(),
                workspace_error: None,
                command_data: json!({"ok": true}),
                command_error: None,
            }
        }
    }

    impl BillingHttpBackend for Fake {
        fn workspace<'a>(
            &'a self,
            request: BillingWorkspaceHttpRequest<'a>,
        ) -> BillingHttpFuture<'a, BillingHttpResponse> {
            Box::pin(async move {
                let customer = request
                    .platform_customer
                    .map(|holding| format!("|{}", holding.as_str()))
                    .unwrap_or_default();
                self.seen.lock().unwrap().push(format!(
                    "workspace|{}|{}{customer}",
                    request.host, request.holding_slug
                ));
                if let Some(error) = self.workspace_error.clone() {
                    return Err(error);
                }
                Ok(BillingHttpResponse {
                    data: self.workspace_data.clone(),
                    context: json!({"userId": "admin"}),
                })
            })
        }

        fn command<'a>(
            &'a self,
            request: BillingCommandHttpRequest<'a>,
        ) -> BillingHttpFuture<'a, BillingHttpResponse> {
            Box::pin(async move {
                let (action, note) = match &request.command {
                    BillingCostCommand::Record(command) => ("cost", command.note.as_str()),
                    BillingCostCommand::Delete(_) => ("delete-cost", ""),
                    BillingCostCommand::Complete(_) => ("complete-costs", ""),
                };
                self.seen.lock().unwrap().push(format!(
                    "command|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    action,
                    request.command.key().as_str(),
                    note
                ));
                if let Some(error) = self.command_error.clone() {
                    return Err(error);
                }
                Ok(BillingHttpResponse {
                    data: self.command_data.clone(),
                    context: json!({"userId": "admin"}),
                })
            })
        }
    }

    const HOST: &str = "acme.example.test";
    const ORIGIN: &str = "https://acme.example.test";
    const KEY: &str = "billing-command-0001";

    fn target(backend: Arc<Fake>) -> BillingHttpTarget {
        BillingHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: ORIGIN.into(),
            backend,
        }
    }

    fn state() -> (BillingHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake::ok());
        (
            BillingHttpState::new(vec![target(fake.clone())]).unwrap(),
            fake,
        )
    }

    fn headers(overrides: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static(HOST));
        headers.insert("content-type", HeaderValue::from_static("application/json"));
        headers.insert("idempotency-key", HeaderValue::from_static(KEY));
        headers.insert("origin", HeaderValue::from_static(ORIGIN));
        for (name, value) in overrides {
            if value.is_empty() {
                headers.remove(*name);
            } else {
                headers.insert(*name, value.parse().unwrap());
            }
        }
        headers
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN_FORBIDDEN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");
    const COMMAND_KEY_REQUIRED: (&str, &str) = (
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    );
    const REQUEST_INVALID: (&str, &str) = (
        "BILLING_REQUEST_INVALID",
        "Use one bounded Billing request.",
    );
    const SOURCE_INVALID: (&str, &str) = (
        "BILLING_SOURCE_INVALID",
        "The current Billing source is invalid.",
    );
    const CONFIGURATION_INVALID: (&str, &str) = (
        "BILLING_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    );
    const INVALID_COST: (&str, &str) = ("INVALID_COST", "Only adjustments may be negative.");

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    fn assert_secured(response: &Response) {
        assert_eq!(response.headers()["content-type"], "application/json");
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }

    fn body_of(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = block_on(to_bytes(response.into_body(), 64 * 1024)).unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn assert_error(response: Response, status: StatusCode, error: (&str, &str)) {
        assert_secured(&response);
        let (actual, body) = body_of(response);
        assert_eq!(actual, status);
        assert_eq!(body, exact_error(error.0, error.1));
    }

    const WORKSPACE_OK: &str = r#"{"context":{"userId":"admin"},"data":{"account":null,"audit":[],"costs":[],"enrollment":null,"invoices":[],"jobs":[],"legacy":null,"now":123,"periods":[],"plans":[],"sandbox":true}}"#;
    const COMMAND_OK: &str = r#"{"context":{"userId":"admin"},"data":{"ok":true}}"#;
    const RECORD_BODY: &[u8] = br#"{"version":4,"reason":"Reviewed actual cost","periodId":"period-10","category":"hosting","amountSatang":12500,"serviceStart":1778000000000,"serviceEnd":1780000000000,"note":"Provider hosting","simulated":false,"evidenceId":"evidence-1"}"#;
    const DELETE_BODY: &[u8] =
        br#"{"version":4,"reason":"Remove incorrect cost","costId":"cost-1"}"#;
    const COMPLETE_BODY: &[u8] =
        br#"{"version":4,"reason":"Reviewed the whole month","periodId":"period-10","complete":true}"#;

    #[test]
    fn workspace_returns_exact_envelope_and_forwards_target() {
        let (state, fake) = state();
        let response = block_on(state.workspace(&headers(&[]), "acme", None));
        assert_secured(&response);
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, WORKSPACE_OK);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["workspace|acme.example.test|acme"]
        );
    }

    #[test]
    fn workspace_platform_selector_is_exact() {
        let fake = Arc::new(Fake::ok());
        let state = BillingHttpState::new(vec![
            target(fake.clone()),
            BillingHttpTarget {
                host: "admin.example.test".into(),
                holding_slug: "erpx".into(),
                company_id: "acme-co".into(),
                origin: "https://admin.example.test".into(),
                backend: fake.clone(),
            },
        ])
        .unwrap();
        let admin = headers(&[
            ("host", "admin.example.test"),
            ("origin", "https://admin.example.test"),
        ]);
        let response = block_on(state.workspace(&admin, "erpx", Some("holdingId=h001")));
        assert_eq!(body_of(response).1, WORKSPACE_OK);
        for query in [
            "holdingId=",
            "holdingId=h001&holdingId=h002",
            "holdingId=h001&other=1",
            "lookUp=h001",
            "holdingId=H001",
        ] {
            assert_error(
                block_on(state.workspace(&admin, "erpx", Some(query))),
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            );
        }
        // A Holding host never carries the platform customer selector.
        assert_error(
            block_on(state.workspace(&headers(&[]), "acme", Some("holdingId=h002"))),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["workspace|admin.example.test|erpx|h001"]
        );
    }

    #[test]
    fn workspace_rejects_unknown_targets_origins_and_bad_backend_data_exact() {
        let (state, fake) = state();
        assert_error(
            block_on(state.workspace(&headers(&[("host", "evil.example.test")]), "acme", None)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        assert_error(
            block_on(state.workspace(&headers(&[]), "other", None)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        assert_error(
            block_on(state.workspace(
                &headers(&[("origin", "https://evil.example.test")]),
                "acme",
                None,
            )),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        let mut duplicated = headers(&[]);
        duplicated.append("origin", HeaderValue::from_static(ORIGIN));
        assert_error(
            block_on(state.workspace(&duplicated, "acme", None)),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());

        let mut bad = Fake::ok();
        bad.workspace_data = json!({});
        let state = BillingHttpState::new(vec![target(Arc::new(bad))]).unwrap();
        assert_error(
            block_on(state.workspace(&headers(&[]), "acme", None)),
            StatusCode::SERVICE_UNAVAILABLE,
            SOURCE_INVALID,
        );

        let mut bad = Fake::ok();
        bad.workspace_data = json!({
            "sandbox": false, "now": 1, "account": null, "enrollment": null,
            "plans": [], "periods": [], "costs": [], "invoices": [],
            "audit": [], "jobs": [], "legacy": null
        });
        let state = BillingHttpState::new(vec![target(Arc::new(bad))]).unwrap();
        assert_error(
            block_on(state.workspace(&headers(&[]), "acme", None)),
            StatusCode::SERVICE_UNAVAILABLE,
            SOURCE_INVALID,
        );

        let mut conflict = Fake::ok();
        conflict.workspace_error = Some(BusinessError::new(
            FailureKind::Conflict,
            "VERSION_CONFLICT",
            "Billing changed. Refresh and review again.",
        ));
        let state = BillingHttpState::new(vec![target(Arc::new(conflict))]).unwrap();
        assert_error(
            block_on(state.workspace(&headers(&[]), "acme", None)),
            StatusCode::CONFLICT,
            (
                "VERSION_CONFLICT",
                "Billing changed. Refresh and review again.",
            ),
        );
    }

    #[test]
    fn record_cost_exact_success_and_transport_edges() {
        let (state, fake) = state();
        let response = block_on(state.record_cost(&headers(&[]), "acme", None, RECORD_BODY));
        assert_secured(&response);
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, COMMAND_OK);

        // A charset parameter and the 180-char key ceiling are accepted edges,
        // matching the retained TS Idempotency-Key bounds.
        let mut bounded = headers(&[("idempotency-key", &"k".repeat(180))]);
        bounded.insert(
            "content-type",
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
        let response = block_on(state.record_cost(&bounded, "acme", None, RECORD_BODY));
        assert_eq!(body_of(response).1, COMMAND_OK);
        let long_key = "k".repeat(180);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                format!("command|acme.example.test|acme|cost|{KEY}|Provider hosting"),
                format!("command|acme.example.test|acme|cost|{long_key}|Provider hosting"),
            ]
        );

        let invalid = StatusCode::UNPROCESSABLE_ENTITY;
        for key in ["", "short12", "billing access 1"] {
            let value = if key.is_empty() { "" } else { key };
            assert_error(
                block_on(state.record_cost(
                    &headers(&[("idempotency-key", value)]),
                    "acme",
                    None,
                    RECORD_BODY,
                )),
                invalid,
                COMMAND_KEY_REQUIRED,
            );
        }
        assert_error(
            block_on(state.record_cost(
                &headers(&[("idempotency-key", &"k".repeat(181))]),
                "acme",
                None,
                RECORD_BODY,
            )),
            invalid,
            COMMAND_KEY_REQUIRED,
        );
        let mut duplicated = headers(&[]);
        duplicated.append("idempotency-key", HeaderValue::from_static(KEY));
        assert_error(
            block_on(state.record_cost(&duplicated, "acme", None, RECORD_BODY)),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.record_cost(
                &headers(&[("content-type", "text/plain")]),
                "acme",
                None,
                RECORD_BODY,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.record_cost(
                &headers(&[("content-type", "")]),
                "acme",
                None,
                RECORD_BODY,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.record_cost(&headers(&[]), "acme", Some("x=1"), RECORD_BODY)),
            invalid,
            REQUEST_INVALID,
        );
        for body in [
            br#"{"version":4,"reason":"Reviewed actual cost","periodId":"period-10","category":"hosting","amountSatang":12500,"serviceStart":1778000000000,"serviceEnd":1780000000000,"note":"Provider","evidenceId":"evidence-1","extra":1}"#
                .as_slice(),
            br#"{"version":4,"reason":"Reviewed actual cost","periodId":"period-10","category":"hosting","amountSatang":12500,"serviceStart":1778000000000,"serviceEnd":1780000000000,"evidenceId":"evidence-1"}"#
                .as_slice(),
            br#"not json"#.as_slice(),
        ] {
            assert_error(
                block_on(state.record_cost(&headers(&[]), "acme", None, body)),
                invalid,
                REQUEST_INVALID,
            );
        }
        let oversized = vec![b'x'; BODY_LIMIT + 1];
        assert_error(
            block_on(state.record_cost(&headers(&[]), "acme", None, &oversized)),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.record_cost(
                &headers(&[]),
                "acme",
                None,
                br#"{"version":4,"reason":"Reviewed actual cost","periodId":"period-10","category":"hosting","amountSatang":-1,"serviceStart":1778000000000,"serviceEnd":1780000000000,"note":"Provider","evidenceId":"evidence-1"}"#,
            )),
            StatusCode::CONFLICT,
            INVALID_COST,
        );
        assert_eq!(fake.seen.lock().unwrap().len(), 2);
    }

    #[test]
    fn delete_and_complete_use_exact_bodies() {
        let (state, fake) = state();
        for (response, _) in [
            (
                block_on(state.delete_cost(&headers(&[]), "acme", None, DELETE_BODY)),
                (),
            ),
            (
                block_on(state.complete_costs(&headers(&[]), "acme", None, COMPLETE_BODY)),
                (),
            ),
        ] {
            assert_secured(&response);
            let (status, body) = body_of(response);
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body, COMMAND_OK);
        }
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                format!("command|acme.example.test|acme|delete-cost|{KEY}|"),
                format!("command|acme.example.test|acme|complete-costs|{KEY}|"),
            ]
        );

        let invalid = StatusCode::UNPROCESSABLE_ENTITY;
        assert_error(
            block_on(state.delete_cost(
                &headers(&[]),
                "acme",
                None,
                br#"{"version":4,"reason":"Remove incorrect cost","costId":"cost-1","extra":1}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.complete_costs(
                &headers(&[]),
                "acme",
                None,
                br#"{"version":4,"reason":"Reviewed the whole month","periodId":"period-10"}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_eq!(fake.seen.lock().unwrap().len(), 2);

        let mut bad = Fake::ok();
        bad.command_data = json!({"ok": false});
        let state = BillingHttpState::new(vec![target(Arc::new(bad))]).unwrap();
        assert_error(
            block_on(state.delete_cost(&headers(&[]), "acme", None, DELETE_BODY)),
            StatusCode::SERVICE_UNAVAILABLE,
            SOURCE_INVALID,
        );

        let mut conflict = Fake::ok();
        conflict.command_error = Some(BusinessError::new(
            FailureKind::Conflict,
            "VERSION_CONFLICT",
            "Billing changed. Refresh and review again.",
        ));
        let state = BillingHttpState::new(vec![target(Arc::new(conflict))]).unwrap();
        assert_error(
            block_on(state.complete_costs(&headers(&[]), "acme", None, COMPLETE_BODY)),
            StatusCode::CONFLICT,
            (
                "VERSION_CONFLICT",
                "Billing changed. Refresh and review again.",
            ),
        );
    }

    #[test]
    fn routes_by_context_company_and_rejects_closed() {
        let alpha = target(Arc::new(Fake::ok()));
        let mut beta = target(Arc::new(Fake::ok()));
        beta.company_id = "beacon-co".into();
        let state = BillingHttpState::new(vec![alpha, beta]).unwrap();
        let beacon_headers = headers(&[("x-erpx-context-company", "beacon-co")]);
        let parsed = state.target(&beacon_headers, "acme", false).unwrap();
        assert_eq!(parsed.target.company_id, "beacon-co");
        let acme_headers = headers(&[("x-erpx-context-company", "acme-co")]);
        let parsed = state.target(&acme_headers, "acme", false).unwrap();
        assert_eq!(parsed.target.company_id, "acme-co");
        let error = state
            .target(
                &headers(&[("x-erpx-context-company", "other-co")]),
                "acme",
                false,
            )
            .err()
            .unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(
            error.message,
            "Your work role changed. Reload and review before submitting."
        );
        let error = state.target(&headers(&[]), "acme", false).err().unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(
            error.message,
            "Select the Company before reading this Holding workspace."
        );
    }

    #[test]
    fn invalid_configuration_is_exact() {
        let backend = || Arc::new(Fake::ok()) as Arc<dyn BillingHttpBackend>;
        let valid = || BillingHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: ORIGIN.into(),
            backend: backend(),
        };
        assert!(billing_router(vec![valid()]).is_ok());
        let mut cases = vec![
            BillingHttpTarget {
                host: "".into(),
                ..valid()
            },
            BillingHttpTarget {
                holding_slug: "ACME".into(),
                ..valid()
            },
            BillingHttpTarget {
                holding_slug: "a".repeat(129),
                ..valid()
            },
            BillingHttpTarget {
                holding_slug: "".into(),
                ..valid()
            },
            BillingHttpTarget {
                origin: "http://acme.example.test".into(),
                ..valid()
            },
            BillingHttpTarget {
                origin: "https://acme.example.test/path".into(),
                ..valid()
            },
            BillingHttpTarget {
                origin: "https://acme.example.test:8443".into(),
                ..valid()
            },
            BillingHttpTarget {
                origin: "".into(),
                ..valid()
            },
        ];
        cases.push(valid());
        // The last case duplicates the first valid target's key.
        let mut last = cases.pop().unwrap();
        let duplicate_pair = vec![valid(), std::mem::replace(&mut last, valid())];
        for targets in cases
            .into_iter()
            .map(|one| vec![one])
            .chain([duplicate_pair])
        {
            let error = billing_router(targets).unwrap_err();
            assert_eq!((error.code, error.message), CONFIGURATION_INVALID);
        }
    }

    const WORKSPACE_ROUTE: &str = "/api/v1/holdings/acme/billing";
    const RECORD_ROUTE: &str = "/api/v1/holdings/acme/billing/costs/record";
    const DELETE_ROUTE: &str = "/api/v1/holdings/acme/billing/costs/delete";
    const COMPLETE_ROUTE: &str = "/api/v1/holdings/acme/billing/costs/complete";

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let router = billing_router(vec![target(fake)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_string();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
        (status, head, body)
    }

    fn raw_get(path: &str, host: &str, origin: Option<&str>) -> String {
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: close\r\n\r\n")
    }

    fn raw_post(
        path: &str,
        host: &str,
        origin: Option<&str>,
        key: Option<&str>,
        body: &str,
    ) -> String {
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n{origin}{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn router_serves_core_routes_and_rejects_edges_exact() {
        let fake = Arc::new(Fake::ok());
        let addr = serve_router(fake.clone()).await;
        let record = std::str::from_utf8(RECORD_BODY).unwrap();
        let delete = std::str::from_utf8(DELETE_BODY).unwrap();
        let complete = std::str::from_utf8(COMPLETE_BODY).unwrap();

        let (status, head, text) =
            http_raw(addr, raw_get(WORKSPACE_ROUTE, HOST, Some(ORIGIN))).await;
        assert_eq!(status, 200);
        assert_eq!(text, WORKSPACE_OK);
        assert!(
            head.to_ascii_lowercase()
                .contains("cache-control: private, no-store")
        );

        // House convention across the billing routers: absent Origin is
        // served, present Origin must be exact.
        let (status, _, text) = http_raw(addr, raw_get(WORKSPACE_ROUTE, HOST, None)).await;
        assert_eq!(status, 200);
        assert_eq!(text, WORKSPACE_OK);

        let (status, _, text) = http_raw(
            addr,
            raw_get(WORKSPACE_ROUTE, HOST, Some("https://evil.test")),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));

        let (status, _, text) =
            http_raw(addr, raw_get(WORKSPACE_ROUTE, "evil.example.test", None)).await;
        assert_eq!(status, 404);
        assert_eq!(text, exact_error(NOT_FOUND.0, NOT_FOUND.1));

        for (route, body) in [
            (RECORD_ROUTE, record),
            (DELETE_ROUTE, delete),
            (COMPLETE_ROUTE, complete),
        ] {
            let (status, _, text) =
                http_raw(addr, raw_post(route, HOST, Some(ORIGIN), Some(KEY), body)).await;
            assert_eq!(status, 200, "{route}");
            assert_eq!(text, COMMAND_OK, "{route}");
        }

        let (status, _, text) = http_raw(
            addr,
            raw_post(
                RECORD_ROUTE,
                HOST,
                Some("https://evil.test"),
                Some(KEY),
                record,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));

        let (status, _, text) = http_raw(
            addr,
            raw_post(RECORD_ROUTE, HOST, Some(ORIGIN), None, record),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            text,
            exact_error(COMMAND_KEY_REQUIRED.0, COMMAND_KEY_REQUIRED.1)
        );

        let duplicate_origin = format!(
            "POST {RECORD_ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nContent-Type: application/json\r\nOrigin: {ORIGIN}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: {KEY}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{record}",
            record.len()
        );
        let (status, _, text) = http_raw(addr, duplicate_origin).await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        let oversized = "x".repeat(BODY_LIMIT + 1);
        let (status, _, text) = http_raw(
            addr,
            raw_post(RECORD_ROUTE, HOST, Some(ORIGIN), Some(KEY), &oversized),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        let (status, _, text) = http_raw(addr, raw_get(RECORD_ROUTE, HOST, None)).await;
        assert_eq!(status, 405);
        assert_eq!(text, "");

        let (status, _, text) = http_raw(
            addr,
            raw_post(WORKSPACE_ROUTE, HOST, Some(ORIGIN), Some(KEY), record),
        )
        .await;
        assert_eq!(status, 405);
        assert_eq!(text, "");

        let (status, _, text) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/acme/billing/unknown",
                HOST,
                Some(ORIGIN),
                Some(KEY),
                record,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, "");

        let (status, _, text) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/acme/billing/costs/record/",
                HOST,
                Some(ORIGIN),
                Some(KEY),
                record,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, "");

        let expected: Vec<String> = vec![
            "workspace|acme.example.test|acme".into(),
            "workspace|acme.example.test|acme".into(),
            format!("command|acme.example.test|acme|cost|{KEY}|Provider hosting"),
            format!("command|acme.example.test|acme|delete-cost|{KEY}|"),
            format!("command|acme.example.test|acme|complete-costs|{KEY}|"),
        ];
        assert_eq!(fake.seen.lock().unwrap().as_slice(), expected.as_slice());
    }
}
