//! Owner-local HTTP ingress for native `revise-plan` / `assign-target`.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! Idempotency-Key, bounded exact JSON. Session/authority/serializable
//! Control unit are composition backend responsibilities (nearest pattern:
//! `target_rate_http.rs` / `billing_http.rs`).
use crate::domain::admin_command::AssignTarget;
use crate::domain::command::request_invalid;
use crate::plans::model::RevisePlan;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type BillingAdminCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum BillingAdminCommand {
    RevisePlan(RevisePlan),
    AssignTarget(AssignTarget),
}

impl BillingAdminCommand {
    pub fn validate(&self) -> Result<(), BusinessError> {
        match self {
            Self::RevisePlan(c) => {
                c.validate()?;
                Ok(())
            }
            Self::AssignTarget(c) => {
                c.validate()?;
                Ok(())
            }
        }
    }
}

pub struct BillingAdminCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: BillingAdminCommand,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingAdminCommandHttpResponse {
    pub data: Value,
    pub context: Value,
}

pub trait BillingAdminCommandHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: BillingAdminCommandHttpRequest<'a>,
    ) -> BillingAdminCommandHttpFuture<'a, BillingAdminCommandHttpResponse>;
}

pub struct BillingAdminCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    pub origin: String,
    pub backend: Arc<dyn BillingAdminCommandHttpBackend>,
}

pub struct BillingAdminCommandHttpState {
    targets: BTreeMap<(String, String, String), BillingAdminCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingAdminCommandHttpTarget,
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
        "BILLING_ADMIN_SOURCE_INVALID",
        "The native Billing admin response is unavailable.",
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
struct RevisePlanBody {
    version: i64,
    reason: String,
    plan_id: Option<String>,
    support_satang: Option<i64>,
    plan_revision: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AssignTargetBody {
    version: i64,
    reason: String,
    target_month: String,
    target_mode: String,
    price_id: Option<String>,
}

#[derive(Clone, Copy)]
enum Kind {
    Revise,
    Assign,
}

impl BillingAdminCommandHttpState {
    pub fn new(targets: Vec<BillingAdminCommandHttpTarget>) -> Result<Self, BusinessError> {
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
                    "BILLING_ADMIN_HTTP_CONFIGURATION_INVALID",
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

    pub async fn revise_plan(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        self.dispatch(headers, holding_slug, query, body, Kind::Revise)
            .await
    }

    pub async fn assign_target(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        self.dispatch(headers, holding_slug, query, body, Kind::Assign)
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
            Kind::Revise => {
                let parsed = serde_json::from_slice::<RevisePlanBody>(body)
                    .map_err(|_| request_invalid())?;
                BillingAdminCommand::RevisePlan(RevisePlan {
                    key,
                    expected_version: parsed.version,
                    reason: parsed.reason,
                    plan_id: parsed.plan_id,
                    support_satang: parsed.support_satang,
                    plan_revision: parsed.plan_revision,
                })
            }
            Kind::Assign => {
                let parsed = serde_json::from_slice::<AssignTargetBody>(body)
                    .map_err(|_| request_invalid())?;
                BillingAdminCommand::AssignTarget(AssignTarget {
                    key,
                    expected_version: parsed.version,
                    reason: parsed.reason,
                    target_month: parsed.target_month,
                    target_mode: parsed.target_mode,
                    price_id: parsed.price_id,
                })
            }
        };
        command.validate()?;
        let response = target
            .target
            .backend
            .command(BillingAdminCommandHttpRequest {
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

async fn revise_handler(
    State(state): State<Arc<BillingAdminCommandHttpState>>,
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
        .revise_plan(&headers, &holding_slug, query.as_deref(), &body)
        .await
}

async fn assign_handler(
    State(state): State<Arc<BillingAdminCommandHttpState>>,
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
        .assign_target(&headers, &holding_slug, query.as_deref(), &body)
        .await
}

pub fn billing_admin_command_router(
    targets: Vec<BillingAdminCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingAdminCommandHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/plans/revise",
            post(revise_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/target/assign",
            post(assign_handler),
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

    impl BillingAdminCommandHttpBackend for Fake {
        fn command<'a>(
            &'a self,
            request: BillingAdminCommandHttpRequest<'a>,
        ) -> BillingAdminCommandHttpFuture<'a, BillingAdminCommandHttpResponse> {
            Box::pin(async move {
                let label = match &request.command {
                    BillingAdminCommand::RevisePlan(c) => format!(
                        "revise:{}:{}:{}",
                        c.plan_id.as_deref().unwrap_or_default(),
                        c.support_satang.unwrap_or(-1),
                        c.plan_revision.unwrap_or(-1)
                    ),
                    BillingAdminCommand::AssignTarget(c) => format!(
                        "assign:{}:{}:{}",
                        c.target_month,
                        c.target_mode,
                        c.price_id.as_deref().unwrap_or_default()
                    ),
                };
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("{}:{}", request.holding_slug, label));
                Ok(BillingAdminCommandHttpResponse {
                    data: self.data.clone(),
                    context: json!({"companyId": "acme-co"}),
                })
            })
        }
    }

    fn state() -> (BillingAdminCommandHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake::ok());
        let state = BillingAdminCommandHttpState::new(vec![BillingAdminCommandHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        (state, fake)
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
    const REQUEST_INVALID: (&str, &str) = (
        "BILLING_REQUEST_INVALID",
        "Use one bounded Billing request.",
    );
    const COMMAND_KEY_REQUIRED: (&str, &str) = (
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    );
    const SOURCE_INVALID: (&str, &str) = (
        "BILLING_ADMIN_SOURCE_INVALID",
        "The native Billing admin response is unavailable.",
    );
    const PLAN_REQUIRED: (&str, &str) = ("PLAN_REQUIRED", "Choose the plan and new Support price.");
    const INFRASTRUCTURE_SUPPORT_ZERO: (&str, &str) = (
        "INFRASTRUCTURE_SUPPORT_ZERO",
        "Infrastructure Only must have zero Support.",
    );
    const TARGET_ASSIGNMENT_REQUIRED: (&str, &str) = (
        "TARGET_ASSIGNMENT_REQUIRED",
        "Choose a target month and mode.",
    );
    const CONFIGURATION_INVALID: (&str, &str) = (
        "BILLING_ADMIN_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    );
    const SUCCESS: &str = r#"{"context":{"companyId":"acme-co"},"data":{"ok":true}}"#;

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

    fn assert_success(response: Response) {
        assert_secured(&response);
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, SUCCESS);
    }

    const REVISE: &[u8] = br#"{"version":2,"reason":"Raise standard support price","planId":"standard","supportSatang":9900,"planRevision":3}"#;
    const ASSIGN: &[u8] = br#"{"version":2,"reason":"Assign shadow target price","targetMonth":"2027-01","targetMode":"shadow"}"#;

    #[test]
    fn revise_forwards_exact_plan_facts() {
        let (state, fake) = state();
        let response = block_on(state.revise_plan(
            &headers(Some("http://127.0.0.1:3102"), Some("billing:revise:1")),
            "acme",
            None,
            REVISE,
        ));
        assert_success(response);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["acme:revise:standard:9900:3"]
        );
    }

    #[test]
    fn assign_forwards_exact_target_facts() {
        let (state, fake) = state();
        let response = block_on(state.assign_target(
            &headers(Some("http://127.0.0.1:3102"), Some("billing:assign:1")),
            "acme",
            None,
            ASSIGN,
        ));
        assert_success(response);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["acme:assign:2027-01:shadow:"]
        );

        // A charset parameter and a 180-char key are the exact accepted edges.
        let mut bounded = headers(Some("http://127.0.0.1:3102"), Some(&"k".repeat(180)));
        bounded.insert(
            "content-type",
            "application/json; charset=utf-8".parse().unwrap(),
        );
        assert_success(block_on(
            state.assign_target(&bounded, "acme", None, ASSIGN),
        ));
    }

    #[test]
    fn rejects_wrong_origin_holding_key_and_body() {
        let (state, fake) = state();
        let origin = Some("http://127.0.0.1:3102");
        let key = Some("billing:revise:1");

        assert_error(
            block_on(state.revise_plan(
                &headers(Some("https://evil.test"), key),
                "acme",
                None,
                REVISE,
            )),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert_error(
            block_on(state.revise_plan(&headers(origin, key), "other", None, REVISE)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        assert_error(
            block_on(state.revise_plan(&headers(origin, None), "acme", None, REVISE)),
            StatusCode::UNPROCESSABLE_ENTITY,
            COMMAND_KEY_REQUIRED,
        );
        assert_error(
            block_on(state.revise_plan(
                &headers(origin, key),
                "acme",
                None,
                br#"{"version":2,"reason":"Raise standard support price","planId":"standard","supportSatang":9900,"planRevision":3,"extra":true}"#,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn rejects_infrastructure_support_and_bad_month() {
        let (state, _) = state();
        let infra = br#"{"version":2,"reason":"Infrastructure must be zero","planId":"infrastructure","supportSatang":100,"planRevision":1}"#;
        let r = block_on(state.revise_plan(
            &headers(Some("http://127.0.0.1:3102"), Some("billing:revise:2")),
            "acme",
            None,
            infra,
        ));
        assert_error(r, StatusCode::CONFLICT, INFRASTRUCTURE_SUPPORT_ZERO);
        let bad = br#"{"version":2,"reason":"Assign shadow target price","targetMonth":"2027-13","targetMode":"shadow"}"#;
        let r = block_on(state.assign_target(
            &headers(Some("http://127.0.0.1:3102"), Some("billing:assign:2")),
            "acme",
            None,
            bad,
        ));
        assert_error(r, StatusCode::CONFLICT, TARGET_ASSIGNMENT_REQUIRED);
    }

    #[test]
    fn revise_rejects_domain_edges_exact() {
        let (state, fake) = state();
        let headers = headers(Some("http://127.0.0.1:3102"), Some("billing:revise:3"));
        let invalid = StatusCode::UNPROCESSABLE_ENTITY;

        assert_error(
            block_on(state.revise_plan(
                &headers,
                "acme",
                None,
                br#"{"version":2,"reason":"Raise standard support price"}"#,
            )),
            StatusCode::CONFLICT,
            PLAN_REQUIRED,
        );
        assert_error(
            block_on(state.revise_plan(
                &headers,
                "acme",
                None,
                br#"{"version":2,"reason":"Raise standard support price","planId":"enterprise","supportSatang":9900,"planRevision":3}"#,
            )),
            StatusCode::CONFLICT,
            PLAN_REQUIRED,
        );
        assert_error(
            block_on(state.revise_plan(
                &headers,
                "acme",
                None,
                br#"{"version":-1,"reason":"Raise standard support price","planId":"standard","supportSatang":9900,"planRevision":3}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.revise_plan(
                &headers,
                "acme",
                None,
                br#"{"version":2,"reason":"Raise standard support price","planId":"standard","supportSatang":-5,"planRevision":3}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.revise_plan(
                &headers,
                "acme",
                None,
                br#"{"version":2,"reason":"Raise standard support price","planId":"standard","supportSatang":9900,"planRevision":0}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());

        // Infrastructure at zero Support is the exact accepted revision.
        assert_success(block_on(state.revise_plan(
            &headers,
            "acme",
            None,
            br#"{"version":2,"reason":"Keep infrastructure at zero","planId":"infrastructure","supportSatang":0,"planRevision":1}"#,
        )));
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["acme:revise:infrastructure:0:1"]
        );
    }

    #[test]
    fn assign_rejects_domain_edges_exact() {
        let (state, fake) = state();
        let headers = headers(Some("http://127.0.0.1:3102"), Some("billing:assign:3"));

        assert_error(
            block_on(state.assign_target(
                &headers,
                "acme",
                None,
                br#"{"version":2,"reason":"Assign live target price","targetMonth":"2027-01","targetMode":"live"}"#,
            )),
            StatusCode::CONFLICT,
            TARGET_ASSIGNMENT_REQUIRED,
        );
        assert_error(
            block_on(state.assign_target(
                &headers,
                "acme",
                None,
                br#"{"version":2,"reason":"Assign shadow target price","targetMonth":"2027-01","targetMode":"shadow","priceId":""}"#,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.assign_target(
                &headers,
                "acme",
                None,
                br#"{"version":2,"reason":"Assign shadow target price","targetMode":"shadow"}"#,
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
        let key = Some("billing:revise:4");
        let invalid = StatusCode::UNPROCESSABLE_ENTITY;

        assert_error(
            block_on(state.revise_plan(&headers(origin, key), "acme", Some("x=1"), REVISE)),
            invalid,
            REQUEST_INVALID,
        );

        let mut plain = headers(origin, key);
        plain.insert("content-type", "text/plain".parse().unwrap());
        assert_error(
            block_on(state.revise_plan(&plain, "acme", None, REVISE)),
            invalid,
            REQUEST_INVALID,
        );

        let mut no_content_type = headers(origin, key);
        no_content_type.remove("content-type");
        assert_error(
            block_on(state.revise_plan(&no_content_type, "acme", None, REVISE)),
            invalid,
            REQUEST_INVALID,
        );

        let mut no_host = headers(origin, key);
        no_host.remove("host");
        assert_error(
            block_on(state.revise_plan(&no_host, "acme", None, REVISE)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );

        let mut duplicate_key = headers(origin, key);
        duplicate_key.append(
            header::HeaderName::from_static("idempotency-key"),
            HeaderValue::from_static("billing:revise:5"),
        );
        assert_error(
            block_on(state.revise_plan(&duplicate_key, "acme", None, REVISE)),
            invalid,
            REQUEST_INVALID,
        );

        let mut duplicate_host = headers(origin, key);
        duplicate_host.append(
            header::HeaderName::from_static("host"),
            HeaderValue::from_static("other.erpxbrowser.test:3102"),
        );
        assert_error(
            block_on(state.revise_plan(&duplicate_host, "acme", None, REVISE)),
            invalid,
            REQUEST_INVALID,
        );

        assert_error(
            block_on(state.revise_plan(&headers(origin, Some("abc:1")), "acme", None, REVISE)),
            invalid,
            COMMAND_KEY_REQUIRED,
        );
        assert_error(
            block_on(state.revise_plan(
                &headers(origin, Some(&"k".repeat(181))),
                "acme",
                None,
                REVISE,
            )),
            invalid,
            COMMAND_KEY_REQUIRED,
        );
        assert_error(
            block_on(state.revise_plan(
                &headers(origin, Some("billing revise 1")),
                "acme",
                None,
                REVISE,
            )),
            invalid,
            COMMAND_KEY_REQUIRED,
        );
        assert_error(
            block_on(state.revise_plan(
                &headers(origin, key),
                "acme",
                None,
                &vec![b' '; BODY_LIMIT + 1],
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.revise_plan(&headers(origin, key), "acme", None, b"{not json")),
            invalid,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn source_invalid_exact() {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            data: json!({"ok": false}),
        });
        let state = BillingAdminCommandHttpState::new(vec![BillingAdminCommandHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        assert_error(
            block_on(state.revise_plan(
                &headers(Some("http://127.0.0.1:3102"), Some("billing:revise:6")),
                "acme",
                None,
                REVISE,
            )),
            StatusCode::SERVICE_UNAVAILABLE,
            SOURCE_INVALID,
        );
    }

    #[test]
    fn routes_by_context_company_and_rejects_closed() {
        fn target(company_id: &str) -> BillingAdminCommandHttpTarget {
            BillingAdminCommandHttpTarget {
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
            BillingAdminCommandHttpState::new(vec![target("acme-co"), target("beacon-co")])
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
    fn configuration_invalid_exact() {
        let fake = Arc::new(Fake::ok());
        let target = || BillingAdminCommandHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        };
        let duplicate = BillingAdminCommandHttpState::new(vec![target(), target()])
            .err()
            .unwrap();
        assert_eq!(duplicate.code, CONFIGURATION_INVALID.0);
        assert_eq!(duplicate.message, CONFIGURATION_INVALID.1);
        let mut bad_origin = target();
        bad_origin.origin = "https://evil.test/path".into();
        let invalid = BillingAdminCommandHttpState::new(vec![bad_origin])
            .err()
            .unwrap();
        assert_eq!(invalid.code, CONFIGURATION_INVALID.0);
        assert_eq!(invalid.message, CONFIGURATION_INVALID.1);
        assert!(billing_admin_command_router(vec![target()]).is_ok());
        let router_error = billing_admin_command_router(vec![target(), target()]).unwrap_err();
        assert_eq!(router_error.code, CONFIGURATION_INVALID.0);
    }

    #[tokio::test]
    async fn handlers_serve_exact_success_and_query_rejection() {
        use erpx_platform_runtime_server::public::http_support::body::Body;

        let (state, fake) = state();
        let state = Arc::new(state);

        fn request(uri: &str, body: &[u8]) -> Request {
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("host", "holding.erpxbrowser.test:3102")
                .header("origin", "http://127.0.0.1:3102")
                .header("idempotency-key", "billing:handler:1")
                .header("content-type", "application/json")
                .body(Body::from(body.to_vec()))
                .unwrap()
        }

        async fn assert_success_async(response: Response) {
            assert_secured(&response);
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
            assert_eq!(String::from_utf8(bytes.to_vec()).unwrap(), SUCCESS);
        }

        let response = revise_handler(
            State(state.clone()),
            Path("acme".into()),
            request("/api/v1/holdings/acme/billing/plans/revise", REVISE),
        )
        .await;
        assert_success_async(response).await;
        let response = assign_handler(
            State(state.clone()),
            Path("acme".into()),
            request("/api/v1/holdings/acme/billing/target/assign", ASSIGN),
        )
        .await;
        assert_success_async(response).await;
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["acme:revise:standard:9900:3", "acme:assign:2027-01:shadow:"]
        );

        let response = revise_handler(
            State(state),
            Path("acme".into()),
            request("/api/v1/holdings/acme/billing/plans/revise?x=1", REVISE),
        )
        .await;
        assert_secured(&response);
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        assert_eq!(
            String::from_utf8(bytes.to_vec()).unwrap(),
            exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1)
        );
    }
}
