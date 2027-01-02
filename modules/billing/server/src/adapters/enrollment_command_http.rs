//! Owner-local HTTP ingress for native `change-plan` / `cancel-hosted` /
//! `withdraw`.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! Idempotency-Key, bounded exact JSON. Session/authority/serializable
//! Control unit are composition backend responsibilities (nearest pattern:
//! `admin_command_http.rs`).
use crate::domain::command::request_invalid;
use crate::domain::enrollment_command::{CancelHosted, ChangePlan, EnrollmentCommand, Withdraw};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type BillingEnrollmentCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum BillingEnrollmentCommand {
    ChangePlan(ChangePlan),
    CancelHosted(CancelHosted),
    Withdraw(Withdraw),
}

impl BillingEnrollmentCommand {
    pub fn validate(&self) -> Result<(), BusinessError> {
        match self {
            Self::ChangePlan(c) => {
                EnrollmentCommand::ChangePlan(c.clone()).validate()?;
                Ok(())
            }
            Self::CancelHosted(c) => {
                EnrollmentCommand::CancelHosted(c.clone()).validate()?;
                Ok(())
            }
            Self::Withdraw(c) => {
                EnrollmentCommand::Withdraw(c.clone()).validate()?;
                Ok(())
            }
        }
    }
}

impl From<BillingEnrollmentCommand> for EnrollmentCommand {
    fn from(command: BillingEnrollmentCommand) -> Self {
        match command {
            BillingEnrollmentCommand::ChangePlan(c) => Self::ChangePlan(c),
            BillingEnrollmentCommand::CancelHosted(c) => Self::CancelHosted(c),
            BillingEnrollmentCommand::Withdraw(c) => Self::Withdraw(c),
        }
    }
}

pub struct BillingEnrollmentCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: BillingEnrollmentCommand,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingEnrollmentCommandHttpResponse {
    pub data: Value,
    pub context: Value,
}

pub trait BillingEnrollmentCommandHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: BillingEnrollmentCommandHttpRequest<'a>,
    ) -> BillingEnrollmentCommandHttpFuture<'a, BillingEnrollmentCommandHttpResponse>;
}

pub struct BillingEnrollmentCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    pub origin: String,
    pub backend: Arc<dyn BillingEnrollmentCommandHttpBackend>,
}

pub struct BillingEnrollmentCommandHttpState {
    targets: BTreeMap<(String, String, String), BillingEnrollmentCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingEnrollmentCommandHttpTarget,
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

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_ENROLLMENT_SOURCE_INVALID",
        "The native Billing enrollment response is unavailable.",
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
    }) || origin
        .strip_prefix("http://127.0.0.1:")
        .is_some_and(|port| {
            !port.is_empty() && port.chars().count() <= 5 && port.bytes().all(|byte| byte.is_ascii_digit())
        })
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ChangePlanBody {
    version: i64,
    reason: String,
    plan_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct EnrollmentBody {
    version: i64,
    reason: String,
}

#[derive(Clone, Copy)]
enum Kind {
    Change,
    Cancel,
    Withdraw,
}

impl BillingEnrollmentCommandHttpState {
    pub fn new(targets: Vec<BillingEnrollmentCommandHttpTarget>) -> Result<Self, BusinessError> {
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
                    "BILLING_ENROLLMENT_HTTP_CONFIGURATION_INVALID",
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
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?.ok_or_else(missing)?;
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
        if unique_header(headers, "origin")?.is_none_or(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    pub async fn change_plan(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        self.dispatch(headers, holding_slug, query, body, Kind::Change)
            .await
    }

    pub async fn cancel_hosted(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        self.dispatch(headers, holding_slug, query, body, Kind::Cancel)
            .await
    }

    pub async fn withdraw(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        self.dispatch(headers, holding_slug, query, body, Kind::Withdraw)
            .await
    }

    async fn dispatch(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
        kind: Kind,
    ) -> Response {
        match self
            .dispatch_inner(headers, holding_slug, query, body, kind)
            .await
        {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn dispatch_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
        kind: Kind,
    ) -> Result<Response, BusinessError> {
        if query.is_some() {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        let content_type = unique_header(headers, "content-type")?
            .unwrap_or_default()
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(request_invalid());
        }
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(command_key_required)?;
        if !(8..=180).contains(&key.chars().count())
            || !key.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-')
            })
        {
            return Err(command_key_required());
        }
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let key = CommandKey::new(key)?;
        let command = match kind {
            Kind::Change => {
                let parsed = serde_json::from_slice::<ChangePlanBody>(body)
                    .map_err(|_| request_invalid())?;
                BillingEnrollmentCommand::ChangePlan(ChangePlan {
                    key,
                    expected_version: parsed.version,
                    reason: parsed.reason,
                    plan_id: parsed.plan_id,
                })
            }
            Kind::Cancel => {
                let parsed = serde_json::from_slice::<EnrollmentBody>(body)
                    .map_err(|_| request_invalid())?;
                BillingEnrollmentCommand::CancelHosted(CancelHosted {
                    key,
                    expected_version: parsed.version,
                    reason: parsed.reason,
                })
            }
            Kind::Withdraw => {
                let parsed = serde_json::from_slice::<EnrollmentBody>(body)
                    .map_err(|_| request_invalid())?;
                BillingEnrollmentCommand::Withdraw(Withdraw {
                    key,
                    expected_version: parsed.version,
                    reason: parsed.reason,
                })
            }
        };
        command.validate()?;
        let response = target
            .target
            .backend
            .command(BillingEnrollmentCommandHttpRequest {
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

async fn change_handler(
    State(state): State<Arc<BillingEnrollmentCommandHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .change_plan(&headers, &holding_slug, query.as_deref(), &body)
        .await
}

async fn cancel_handler(
    State(state): State<Arc<BillingEnrollmentCommandHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .cancel_hosted(&headers, &holding_slug, query.as_deref(), &body)
        .await
}

async fn withdraw_handler(
    State(state): State<Arc<BillingEnrollmentCommandHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .withdraw(&headers, &holding_slug, query.as_deref(), &body)
        .await
}

pub fn billing_enrollment_command_router(
    targets: Vec<BillingEnrollmentCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingEnrollmentCommandHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/plans/change",
            post(change_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/hosted/cancel",
            post(cancel_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/hosted/withdraw",
            post(withdraw_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        data: Value,
    }

    impl Fake {
        fn ok() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                data: json!({"ok": true}),
            }
        }
    }

    impl BillingEnrollmentCommandHttpBackend for Fake {
        fn command<'a>(
            &'a self,
            request: BillingEnrollmentCommandHttpRequest<'a>,
        ) -> BillingEnrollmentCommandHttpFuture<'a, BillingEnrollmentCommandHttpResponse> {
            Box::pin(async move {
                let label = match &request.command {
                    BillingEnrollmentCommand::ChangePlan(c) => {
                        format!("change-plan:{}", c.plan_id.as_deref().unwrap_or_default())
                    }
                    BillingEnrollmentCommand::CancelHosted(_) => "cancel-hosted".into(),
                    BillingEnrollmentCommand::Withdraw(_) => "withdraw".into(),
                };
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("{}:{}", request.holding_slug, label));
                Ok(BillingEnrollmentCommandHttpResponse {
                    data: self.data.clone(),
                    context: json!({"companyId": "acme-co"}),
                })
            })
        }
    }

    fn target_state(fake: Arc<Fake>) -> BillingEnrollmentCommandHttpState {
        BillingEnrollmentCommandHttpState::new(vec![BillingEnrollmentCommandHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake,
        }])
        .unwrap()
    }

    fn state() -> (BillingEnrollmentCommandHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake::ok());
        (target_state(fake.clone()), fake)
    }

    fn headers(origin: Option<&str>, key: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        if let Some(key) = key {
            headers.insert("idempotency-key", key.parse().unwrap());
        }
        headers.insert("content-type", "application/json".parse().unwrap());
        headers
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN_FORBIDDEN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");
    // Both the HTTP transport layer and domain validation share this code.
    const REQUEST_INVALID: (&str, &str) = (
        "BILLING_REQUEST_INVALID",
        "Use one bounded Billing request.",
    );
    const COMMAND_KEY_REQUIRED: (&str, &str) = (
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    );
    const SOURCE_INVALID: (&str, &str) = (
        "BILLING_ENROLLMENT_SOURCE_INVALID",
        "The native Billing enrollment response is unavailable.",
    );
    const PLAN_REQUIRED: (&str, &str) = ("PLAN_REQUIRED", "Choose a plan.");
    const CONFIGURATION_INVALID: (&str, &str) = (
        "BILLING_ENROLLMENT_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    );
    const OK_BODY: &str = r#"{"context":{"companyId":"acme-co"},"data":{"ok":true}}"#;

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

    fn assert_ok(response: Response) {
        assert_secured(&response);
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, OK_BODY);
    }

    const CHANGE: &[u8] =
        br#"{"version":2,"reason":"Move to priority support","planId":"priority"}"#;
    const CANCEL: &[u8] = br#"{"version":2,"reason":"Cancel hosted service"}"#;
    const WITHDRAW: &[u8] = br#"{"version":2,"reason":"Withdraw pending change"}"#;

    #[test]
    fn change_plan_forwards_exact_plan() {
        let (state, fake) = state();
        assert_ok(block_on(state.change_plan(
            &headers(Some("http://127.0.0.1:3102"), Some("billing:change:1")),
            "acme",
            None,
            CHANGE,
        )));
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["acme:change-plan:priority"]
        );

        // A charset parameter and a 180-char key are the exact accepted edges.
        let mut bounded = headers(Some("http://127.0.0.1:3102"), Some(&"k".repeat(180)));
        bounded.insert(
            "content-type",
            "application/json; charset=utf-8".parse().unwrap(),
        );
        assert_ok(block_on(state.change_plan(&bounded, "acme", None, CHANGE)));
    }

    #[test]
    fn cancel_and_withdraw_forward_exact_actions() {
        let (state, fake) = state();
        assert_ok(block_on(state.cancel_hosted(
            &headers(Some("http://127.0.0.1:3102"), Some("billing:cancel:1")),
            "acme",
            None,
            CANCEL,
        )));
        assert_ok(block_on(state.withdraw(
            &headers(Some("http://127.0.0.1:3102"), Some("billing:withdraw:1")),
            "acme",
            None,
            WITHDRAW,
        )));
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["acme:cancel-hosted", "acme:withdraw"]
        );
    }

    #[test]
    fn rejects_wrong_origin_holding_key_and_body() {
        let (state, fake) = state();
        let origin = Some("http://127.0.0.1:3102");
        let key = Some("billing:change:1");

        assert_error(
            block_on(state.change_plan(
                &headers(Some("https://evil.test"), key),
                "acme",
                None,
                CHANGE,
            )),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert_error(
            block_on(state.change_plan(&headers(origin, key), "other", None, CHANGE)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        assert_error(
            block_on(state.change_plan(&headers(origin, None), "acme", None, CHANGE)),
            StatusCode::UNPROCESSABLE_ENTITY,
            COMMAND_KEY_REQUIRED,
        );
        assert_error(
            block_on(state.change_plan(
                &headers(origin, key),
                "acme",
                None,
                br#"{"version":2,"reason":"Move to priority support","planId":"priority","extra":true}"#,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        // `planId` is not part of the cancel/withdraw transport body.
        assert_error(
            block_on(state.withdraw(
                &headers(origin, Some("billing:withdraw:2")),
                "acme",
                None,
                br#"{"version":2,"reason":"Withdraw pending change","planId":"standard"}"#,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn rejects_missing_plan_and_short_reason() {
        let (state, fake) = state();
        let origin = Some("http://127.0.0.1:3102");
        let key = Some("billing:change:2");

        // Missing or unknown plan is the domain PLAN_REQUIRED conflict.
        for body in [
            &br#"{"version":2,"reason":"Move to priority support"}"#[..],
            br#"{"version":2,"reason":"Move to priority support","planId":"enterprise"}"#,
            br#"{"version":2,"reason":"Move to priority support","planId":null}"#,
        ] {
            assert_error(
                block_on(state.change_plan(&headers(origin, key), "acme", None, body)),
                StatusCode::CONFLICT,
                PLAN_REQUIRED,
            );
        }
        assert_error(
            block_on(state.cancel_hosted(
                &headers(origin, Some("billing:cancel:2")),
                "acme",
                None,
                br#"{"version":2,"reason":"no"}"#,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.withdraw(
                &headers(origin, Some("billing:withdraw:3")),
                "acme",
                None,
                br#"{"version":-1,"reason":"Withdraw pending change"}"#,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn rejects_transport_edges_exact() {
        let (state, fake) = state();
        let origin = Some("http://127.0.0.1:3102");
        let key = Some("billing:change:1");
        let invalid = StatusCode::UNPROCESSABLE_ENTITY;
        let good = headers(origin, key);

        assert_error(
            block_on(state.change_plan(&good, "acme", Some("x=1"), CHANGE)),
            invalid,
            REQUEST_INVALID,
        );

        let mut plain = headers(origin, key);
        plain.insert("content-type", "text/plain".parse().unwrap());
        assert_error(
            block_on(state.change_plan(&plain, "acme", None, CHANGE)),
            invalid,
            REQUEST_INVALID,
        );

        let mut no_content_type = headers(origin, key);
        no_content_type.remove("content-type");
        assert_error(
            block_on(state.change_plan(&no_content_type, "acme", None, CHANGE)),
            invalid,
            REQUEST_INVALID,
        );

        for bad_key in ["short12", "billing change 1", ""] {
            assert_error(
                block_on(state.change_plan(&headers(origin, Some(bad_key)), "acme", None, CHANGE)),
                invalid,
                COMMAND_KEY_REQUIRED,
            );
        }
        assert_error(
            block_on(state.change_plan(
                &headers(origin, Some(&"k".repeat(181))),
                "acme",
                None,
                CHANGE,
            )),
            invalid,
            COMMAND_KEY_REQUIRED,
        );

        let oversized = vec![b'x'; BODY_LIMIT + 1];
        assert_error(
            block_on(state.change_plan(&good, "acme", None, &oversized)),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.change_plan(&good, "acme", None, b"{")),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.change_plan(
                &good,
                "acme",
                None,
                br#"{"version":2,"planId":"priority"}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );

        let mut duplicate_origin = headers(origin, key);
        duplicate_origin.append("origin", "http://127.0.0.1:3102".parse().unwrap());
        assert_error(
            block_on(state.change_plan(&duplicate_origin, "acme", None, CHANGE)),
            invalid,
            REQUEST_INVALID,
        );

        let mut duplicate_key = headers(origin, key);
        duplicate_key.append("idempotency-key", "billing:change:1".parse().unwrap());
        assert_error(
            block_on(state.change_plan(&duplicate_key, "acme", None, CHANGE)),
            invalid,
            REQUEST_INVALID,
        );

        let mut no_host = headers(origin, key);
        no_host.remove("host");
        assert_error(
            block_on(state.change_plan(&no_host, "acme", None, CHANGE)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn source_mismatch_is_unavailable_exact() {
        let fake = Arc::new(Fake {
            data: json!({"ok": false}),
            ..Fake::ok()
        });
        let state = target_state(fake.clone());
        let origin = Some("http://127.0.0.1:3102");
        assert_error(
            block_on(state.change_plan(
                &headers(origin, Some("billing:change:1")),
                "acme",
                None,
                CHANGE,
            )),
            StatusCode::SERVICE_UNAVAILABLE,
            SOURCE_INVALID,
        );
        assert_error(
            block_on(state.cancel_hosted(
                &headers(origin, Some("billing:cancel:1")),
                "acme",
                None,
                CANCEL,
            )),
            StatusCode::SERVICE_UNAVAILABLE,
            SOURCE_INVALID,
        );
        assert_eq!(fake.seen.lock().unwrap().len(), 2);
    }

    #[test]
    fn routes_by_context_company_and_rejects_closed() {
        fn target(company_id: &str) -> BillingEnrollmentCommandHttpTarget {
            BillingEnrollmentCommandHttpTarget {
                host: "holding.erpxbrowser.test:3102".into(),
                holding_slug: "acme".into(),
                company_id: company_id.into(),
                origin: "http://127.0.0.1:3102".into(),
                backend: Arc::new(Fake::ok()),
            }
        }
        fn company_headers(company: Option<&str>) -> HeaderMap {
            let mut headers = headers(Some("http://127.0.0.1:3102"), None);
            if let Some(company) = company {
                headers.insert("x-erpx-context-company", company.parse().unwrap());
            }
            headers
        }
        let state =
            BillingEnrollmentCommandHttpState::new(vec![target("acme-co"), target("beacon-co")])
                .unwrap();
        let beacon_headers = company_headers(Some("beacon-co"));
        let parsed = state.target(&beacon_headers, "acme").unwrap();
        assert_eq!(parsed.target.company_id, "beacon-co");
        let acme_headers = company_headers(Some("acme-co"));
        let parsed = state.target(&acme_headers, "acme").unwrap();
        assert_eq!(parsed.target.company_id, "acme-co");
        let error = state
            .target(&company_headers(Some("other-co")), "acme")
            .err()
            .unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let error = state.target(&company_headers(None), "acme").err().unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_COMPANY_REQUIRED");
    }

    #[test]
    fn configuration_errors_pin_exact_code_and_message() {
        fn target(host: &str, slug: &str, origin: &str) -> BillingEnrollmentCommandHttpTarget {
            BillingEnrollmentCommandHttpTarget {
                host: host.into(),
                holding_slug: slug.into(),
                company_id: "acme-co".into(),
                origin: origin.into(),
                backend: Arc::new(Fake::ok()),
            }
        }
        const HOST: &str = "holding.erpxbrowser.test:3102";
        const ORIGIN: &str = "http://127.0.0.1:3102";
        let valid = || target(HOST, "acme", ORIGIN);
        let cases = vec![
            vec![valid(), valid()],
            vec![target("", "acme", ORIGIN)],
            vec![target(HOST, "", ORIGIN)],
            vec![target(HOST, &"a".repeat(129), ORIGIN)],
            vec![target(HOST, "Acme", ORIGIN)],
            vec![target(HOST, "acme/x", ORIGIN)],
            vec![target(HOST, "acme", "http://acme.example.test")],
            vec![target(HOST, "acme", "https://acme.example.test:443")],
            vec![target(HOST, "acme", "https://acme.example.test/path")],
        ];
        for targets in cases {
            let error = billing_enrollment_command_router(targets).unwrap_err();
            assert_eq!((error.code, error.message), CONFIGURATION_INVALID);
        }
        assert!(billing_enrollment_command_router(vec![valid()]).is_ok());
    }

    const CHANGE_ROUTE: &str = "/api/v1/holdings/acme/billing/plans/change";
    const CANCEL_ROUTE: &str = "/api/v1/holdings/acme/billing/hosted/cancel";
    const WITHDRAW_ROUTE: &str = "/api/v1/holdings/acme/billing/hosted/withdraw";
    const HOST: &str = "holding.erpxbrowser.test:3102";
    const ORIGIN: &str = "http://127.0.0.1:3102";

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let router = billing_enrollment_command_router(vec![BillingEnrollmentCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: ORIGIN.into(),
            backend: fake,
        }])
        .unwrap();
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

    fn raw_post(path: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> String {
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        format!(
            "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nContent-Type: application/json\r\n{origin}{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn router_serves_all_routes_and_rejects_edges_exact() {
        let fake = Arc::new(Fake::ok());
        let addr = serve_router(fake.clone()).await;
        let change = std::str::from_utf8(CHANGE).unwrap();
        let cancel = std::str::from_utf8(CANCEL).unwrap();
        let withdraw = std::str::from_utf8(WITHDRAW).unwrap();

        for (route, key, body) in [
            (CHANGE_ROUTE, "billing:change:1", change),
            (CANCEL_ROUTE, "billing:cancel:1", cancel),
            (WITHDRAW_ROUTE, "billing:withdraw:1", withdraw),
        ] {
            let (status, head, text) =
                http_raw(addr, raw_post(route, Some(ORIGIN), Some(key), body)).await;
            assert_eq!(status, 200, "{route}");
            assert_eq!(text, OK_BODY, "{route}");
            assert!(
                head.to_ascii_lowercase()
                    .contains("cache-control: private, no-store"),
                "{route}"
            );
        }

        let (status, _, text) = http_raw(
            addr,
            raw_post(CHANGE_ROUTE, None, Some("billing:change:1"), change),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));

        let (status, _, text) = http_raw(
            addr,
            raw_post(
                CHANGE_ROUTE,
                Some("https://evil.test"),
                Some("billing:change:1"),
                change,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));

        let duplicate_origin = format!(
            "POST {CHANGE_ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nContent-Type: application/json\r\nOrigin: {ORIGIN}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: billing:change:1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{change}",
            change.len()
        );
        let (status, _, text) = http_raw(addr, duplicate_origin).await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        let oversized = "x".repeat(BODY_LIMIT + 1);
        let (status, _, text) = http_raw(
            addr,
            raw_post(
                CHANGE_ROUTE,
                Some(ORIGIN),
                Some("billing:change:1"),
                &oversized,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        let get =
            format!("GET {CHANGE_ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n");
        let (status, _, text) = http_raw(addr, get).await;
        assert_eq!(status, 405);
        assert_eq!(text, "");

        let (status, _, text) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/acme/billing/unknown",
                Some(ORIGIN),
                Some("billing:change:1"),
                change,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, "");

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "acme:change-plan:priority",
                "acme:cancel-hosted",
                "acme:withdraw",
            ]
        );
    }
}
