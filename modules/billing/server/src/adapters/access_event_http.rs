//! Owner-local HTTP ingress for the native Billing evidence-access audit
//! command.
//!
//! Transport facts only: registered Host/Holding target, exact Origin,
//! Idempotency-Key, bounded exact JSON input and business-error mapping. The
//! Account/Platform session, current Holding authority and serializable Control
//! unit remain composition responsibilities supplied through the backend trait.
//! This module never mints a session, actor or Holding scope.

use crate::adapters::billing_owner_write::BillingOwnerWriteInput;
use crate::domain::access_event::AccessEvent;
use crate::domain::billing_owner_write::OwnerWriteKind;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type BillingAccessEventHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BillingAccessEventHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: AccessEvent,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingAccessEventHttpResponse {
    /// Exact `{ok:true}` command receipt.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

/// One owner-wide write command: an allow-listed `kind` plus positional values.
#[derive(Clone, Debug)]
pub struct BillingOwnerWriteHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: &'a BillingOwnerWriteInput,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
}

#[derive(Clone, Debug)]
pub struct BillingOwnerWriteHttpResponse {
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

/// Composition owns the session, authority and serializable Control unit.
pub trait BillingAccessEventHttpBackend: Send + Sync {
    fn append<'a>(
        &'a self,
        request: BillingAccessEventHttpRequest<'a>,
    ) -> BillingAccessEventHttpFuture<'a, BillingAccessEventHttpResponse>;

    fn owner_write<'a>(
        &'a self,
        request: BillingOwnerWriteHttpRequest<'a>,
    ) -> BillingAccessEventHttpFuture<'a, BillingOwnerWriteHttpResponse>;

    fn execute_owner_write<'a>(
        &'a self,
        _request: BillingOwnerWriteHttpRequest<'a>,
    ) -> BillingAccessEventHttpFuture<'a, Option<BillingOwnerWriteHttpResponse>> {
        Box::pin(async { Ok(None) })
    }
}

pub struct BillingAccessEventHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BillingAccessEventHttpBackend>,
}

pub struct BillingAccessEventHttpState {
    targets: BTreeMap<(String, String, String), BillingAccessEventHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingAccessEventHttpTarget,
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

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "BILLING_ACCESS_EVENT_REQUEST_INVALID",
        "Use one bounded Billing access event request.",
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
        "BILLING_ACCESS_EVENT_SOURCE_INVALID",
        "The native Billing access audit response is unavailable.",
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
struct AccessEventBody {
    event_id: String,
    evidence_id: String,
    outcome: String,
    reason: String,
}

impl BillingAccessEventHttpState {
    pub fn new(targets: Vec<BillingAccessEventHttpTarget>) -> Result<Self, BusinessError> {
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
                    "BILLING_ACCESS_EVENT_HTTP_CONFIGURATION_INVALID",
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

    pub async fn append(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self.append_inner(headers, holding_slug, query, body).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn append_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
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
        let parsed =
            serde_json::from_slice::<AccessEventBody>(body).map_err(|_| request_invalid())?;
        let command = crate::adapters::access_event_postgres::build_access_event(
            crate::adapters::access_event_postgres::access_event_command_key(key)?,
            crate::adapters::access_event_postgres::access_event_id(&parsed.event_id)?,
            crate::adapters::access_event_postgres::access_event_id(&parsed.evidence_id)?,
            crate::adapters::access_event_postgres::access_event_outcome(&parsed.outcome)?,
            parsed.reason,
        );
        command.validate()?;
        let response = target
            .target
            .backend
            .append(BillingAccessEventHttpRequest {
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

    /// Owner-wide typed write: exact Host/Origin/Idempotency-Key, allow-listed
    /// kind, bounded exact JSON. The backend returns the owner-authored
    /// statement, which the caller executes in its own serializable unit.
    pub async fn owner_write(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .owner_write_inner(headers, holding_slug, query, body)
            .await
        {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn owner_write_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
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
        let command =
            serde_json::from_slice::<BillingOwnerWriteInput>(body).map_err(|_| request_invalid())?;
        OwnerWriteKind::parse(&command.kind).map_err(|_| request_invalid())?;
        let _ = HoldingId::new(target.target.holding_slug.as_str()).map_err(|_| request_invalid())?;
        let executed = target
            .target
            .backend
            .execute_owner_write(BillingOwnerWriteHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                command: &command,
                headers,
                key,
            })
            .await?;
        let response = executed.ok_or_else(source_invalid)?;
        if !response.data.is_object() {
            return Err(source_invalid());
        }
        Ok(json_response(
            StatusCode::OK,
            json!({"data": response.data, "context": response.context}),
        ))
    }
}

async fn append_handler(
    State(state): State<Arc<BillingAccessEventHttpState>>,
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
        .append(&headers, &holding_slug, query.as_deref(), &body)
        .await
}

async fn owner_write_handler(
    State(state): State<Arc<BillingAccessEventHttpState>>,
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
        .owner_write(&headers, &holding_slug, query.as_deref(), &body)
        .await
}

pub fn billing_access_event_router(
    targets: Vec<BillingAccessEventHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingAccessEventHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/evidence/access",
            post(append_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/owner-write",
            post(owner_write_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        append_data: Value,
        owner_data: Value,
    }

    fn ok_owner_data() -> Value {
        json!({
            "sql": "UPDATE billing_accounts SET version=version+1 WHERE holding_id=?",
            "values": ["h001"]
        })
    }

    impl Fake {
        fn ok() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                append_data: json!({"ok": true}),
                owner_data: ok_owner_data(),
            }
        }
    }

    impl BillingAccessEventHttpBackend for Fake {
        fn append<'a>(
            &'a self,
            request: BillingAccessEventHttpRequest<'a>,
        ) -> BillingAccessEventHttpFuture<'a, BillingAccessEventHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.command.event_id.as_str(),
                    request.command.outcome.as_str()
                ));
                Ok(BillingAccessEventHttpResponse {
                    data: self.append_data.clone(),
                    context: json!({"companyId": "acme-co"}),
                })
            })
        }

        fn owner_write<'a>(
            &'a self,
            request: BillingOwnerWriteHttpRequest<'a>,
        ) -> BillingAccessEventHttpFuture<'a, BillingOwnerWriteHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}",
                    request.host, request.holding_slug, request.command.kind, request.key
                ));
                Ok(BillingOwnerWriteHttpResponse {
                    data: self.owner_data.clone(),
                    context: json!({"companyId": "acme-co"}),
                })
            })
        }
    }

    struct ExecutingFake {
        seen: Mutex<Vec<String>>,
        data: Value,
    }

    impl ExecutingFake {
        fn ok() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                data: json!({"affected": 1}),
            }
        }
    }

    impl BillingAccessEventHttpBackend for ExecutingFake {
        fn append<'a>(
            &'a self,
            request: BillingAccessEventHttpRequest<'a>,
        ) -> BillingAccessEventHttpFuture<'a, BillingAccessEventHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.command.event_id.as_str(),
                    request.command.outcome.as_str()
                ));
                Ok(BillingAccessEventHttpResponse {
                    data: json!({"ok": true}),
                    context: json!({"companyId": "acme-co"}),
                })
            })
        }

        fn owner_write<'a>(
            &'a self,
            _request: BillingOwnerWriteHttpRequest<'a>,
        ) -> BillingAccessEventHttpFuture<'a, BillingOwnerWriteHttpResponse> {
            Box::pin(async move { Err(source_invalid()) })
        }

        fn execute_owner_write<'a>(
            &'a self,
            request: BillingOwnerWriteHttpRequest<'a>,
        ) -> BillingAccessEventHttpFuture<'a, Option<BillingOwnerWriteHttpResponse>> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.command.kind,
                    request.key,
                    serde_json::to_string(&request.command.values).unwrap()
                ));
                Ok(Some(BillingOwnerWriteHttpResponse {
                    data: self.data.clone(),
                    context: json!({"companyId": "acme-co"}),
                }))
            })
        }
    }

    #[test]
    fn routes_by_context_company_and_rejects_closed() {
        fn company_headers(company: Option<&str>) -> HeaderMap {
            let mut headers = headers(Some("http://127.0.0.1:3102"), None);
            if let Some(company) = company {
                headers.insert("x-erpx-context-company", company.parse().unwrap());
            }
            headers
        }
        fn company_target(company_id: &str) -> BillingAccessEventHttpTarget {
            BillingAccessEventHttpTarget {
                host: "holding.erpxbrowser.test:3102".into(),
                holding_slug: "acme".into(),
                company_id: company_id.into(),
                origin: "http://127.0.0.1:3102".into(),
                backend: Arc::new(Fake::ok()),
            }
        }
        let state = BillingAccessEventHttpState::new(vec![
            company_target("acme-co"),
            company_target("beacon-co"),
        ])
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

    fn target_state(fake: Arc<Fake>) -> BillingAccessEventHttpState {
        BillingAccessEventHttpState::new(vec![BillingAccessEventHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake,
        }])
        .unwrap()
    }

    fn state() -> (BillingAccessEventHttpState, Arc<Fake>) {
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
    const REQUEST_INVALID: (&str, &str) = (
        "BILLING_ACCESS_EVENT_REQUEST_INVALID",
        "Use one bounded Billing access event request.",
    );
    const COMMAND_KEY_REQUIRED: (&str, &str) = (
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    );
    const SOURCE_INVALID: (&str, &str) = (
        "BILLING_ACCESS_EVENT_SOURCE_INVALID",
        "The native Billing access audit response is unavailable.",
    );
    const DOMAIN_REQUEST_INVALID: (&str, &str) = (
        "BILLING_REQUEST_INVALID",
        "Use one bounded Billing request.",
    );
    const CONFIGURATION_INVALID: (&str, &str) = (
        "BILLING_ACCESS_EVENT_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    );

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

    const BODY: &[u8] = br#"{"eventId":"billing-access-1","evidenceId":"evidence-1","outcome":"denied","reason":"EVIDENCE_NOT_AVAILABLE"}"#;

    #[test]
    fn appends_exact_target_and_event() {
        let (state, fake) = state();
        let response = block_on(state.append(
            &headers(Some("http://127.0.0.1:3102"), Some("billing:access:1")),
            "acme",
            None,
            BODY,
        ));
        assert_secured(&response);
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"context":{"companyId":"acme-co"},"data":{"ok":true}}"#
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["holding.erpxbrowser.test:3102:acme:billing-access-1:denied"]
        );

        // A charset parameter and a 180-char key are the exact accepted edges.
        let mut bounded = headers(Some("http://127.0.0.1:3102"), Some(&"k".repeat(180)));
        bounded.insert(
            "content-type",
            "application/json; charset=utf-8".parse().unwrap(),
        );
        let response = block_on(state.append(&bounded, "acme", None, BODY));
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[test]
    fn rejects_wrong_origin_holding_key_and_body() {
        let (state, fake) = state();
        let origin = Some("http://127.0.0.1:3102");
        let key = Some("billing:access:1");

        // The retained TS client pins this exact code, status and message.
        assert_error(
            block_on(state.append(&headers(Some("https://evil.test"), key), "acme", None, BODY)),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert_error(
            block_on(state.append(&headers(origin, key), "other", None, BODY)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        assert_error(
            block_on(state.append(&headers(origin, None), "acme", None, BODY)),
            StatusCode::UNPROCESSABLE_ENTITY,
            COMMAND_KEY_REQUIRED,
        );
        assert_error(
            block_on(state.append(
                &headers(origin, key),
                "acme",
                None,
                br#"{"eventId":"billing-access-1","evidenceId":"evidence-1","outcome":"denied","reason":"EVIDENCE_NOT_AVAILABLE","extra":true}"#,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn append_rejects_transport_edges_exact() {
        let (state, fake) = state();
        let origin = Some("http://127.0.0.1:3102");
        let key = Some("billing:access:1");
        let invalid = StatusCode::UNPROCESSABLE_ENTITY;

        assert_error(
            block_on(state.append(&headers(origin, key), "acme", Some("x=1"), BODY)),
            invalid,
            REQUEST_INVALID,
        );

        let mut plain = headers(origin, key);
        plain.insert("content-type", "text/plain".parse().unwrap());
        assert_error(
            block_on(state.append(&plain, "acme", None, BODY)),
            invalid,
            REQUEST_INVALID,
        );

        let mut no_content_type = headers(origin, key);
        no_content_type.remove("content-type");
        assert_error(
            block_on(state.append(&no_content_type, "acme", None, BODY)),
            invalid,
            REQUEST_INVALID,
        );

        for bad_key in ["short12", "billing access 1", ""] {
            assert_error(
                block_on(state.append(&headers(origin, Some(bad_key)), "acme", None, BODY)),
                invalid,
                COMMAND_KEY_REQUIRED,
            );
        }
        assert_error(
            block_on(state.append(&headers(origin, Some(&"k".repeat(181))), "acme", None, BODY)),
            invalid,
            COMMAND_KEY_REQUIRED,
        );

        let oversized = vec![b'x'; BODY_LIMIT + 1];
        assert_error(
            block_on(state.append(&headers(origin, key), "acme", None, &oversized)),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.append(&headers(origin, key), "acme", None, b"{")),
            invalid,
            REQUEST_INVALID,
        );

        // Domain validation keeps its own exact code, unlike the HTTP layer.
        assert_error(
            block_on(state.append(
                &headers(origin, key),
                "acme",
                None,
                br#"{"eventId":"billing-access-1","evidenceId":"evidence-1","outcome":"maybe","reason":"EVIDENCE_NOT_AVAILABLE"}"#,
            )),
            invalid,
            DOMAIN_REQUEST_INVALID,
        );
        let long_reason = format!(
            r#"{{"eventId":"billing-access-1","evidenceId":"evidence-1","outcome":"denied","reason":"{}"}}"#,
            "x".repeat(201)
        );
        assert_error(
            block_on(state.append(&headers(origin, key), "acme", None, long_reason.as_bytes())),
            invalid,
            DOMAIN_REQUEST_INVALID,
        );

        let mut duplicate_origin = headers(origin, key);
        duplicate_origin.append("origin", "http://127.0.0.1:3102".parse().unwrap());
        assert_error(
            block_on(state.append(&duplicate_origin, "acme", None, BODY)),
            invalid,
            REQUEST_INVALID,
        );

        let mut duplicate_key = headers(origin, key);
        duplicate_key.append("idempotency-key", "billing:access:1".parse().unwrap());
        assert_error(
            block_on(state.append(&duplicate_key, "acme", None, BODY)),
            invalid,
            REQUEST_INVALID,
        );

        let mut no_host = headers(origin, key);
        no_host.remove("host");
        assert_error(
            block_on(state.append(&no_host, "acme", None, BODY)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn append_source_mismatch_is_unavailable_exact() {
        let fake = Arc::new(Fake {
            append_data: json!({"ok": false}),
            ..Fake::ok()
        });
        let state = target_state(fake);
        assert_error(
            block_on(state.append(
                &headers(Some("http://127.0.0.1:3102"), Some("billing:access:1")),
                "acme",
                None,
                BODY,
            )),
            StatusCode::SERVICE_UNAVAILABLE,
            SOURCE_INVALID,
        );
    }

    const OWNER_BODY: &[u8] = br#"{"kind":"increment_account_version","values":["h001"],"now":1}"#;

    #[test]
    fn owner_write_plan_only_backend_fails_closed() {
        let (state, fake) = state();
        assert_error(
            block_on(state.owner_write(
                &headers(Some("http://127.0.0.1:3102"), Some("billing:owner:1")),
                "acme",
                None,
                OWNER_BODY,
            )),
            StatusCode::SERVICE_UNAVAILABLE,
            SOURCE_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn owner_write_executes_through_backend_with_full_payload() {
        let fake = Arc::new(ExecutingFake::ok());
        let state = BillingAccessEventHttpState::new(vec![BillingAccessEventHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        let response = block_on(state.owner_write(
            &headers(Some("http://127.0.0.1:3102"), Some("billing:owner:1")),
            "acme",
            None,
            OWNER_BODY,
        ));
        assert_secured(&response);
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"context":{"companyId":"acme-co"},"data":{"affected":1}}"#
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["holding.erpxbrowser.test:3102:acme:increment_account_version:billing:owner:1:[\"h001\"]"]
        );
        assert_error(
            block_on(state.owner_write(
                &headers(Some("https://evil.test"), Some("billing:owner:1")),
                "acme",
                None,
                OWNER_BODY,
            )),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert_error(
            block_on(state.owner_write(
                &headers(Some("http://127.0.0.1:3102"), Some("billing:owner:1")),
                "other",
                None,
                OWNER_BODY,
            )),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        assert_eq!(fake.seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn owner_write_rejects_unknown_kind_before_backend() {
        let (state, fake) = state();
        assert_error(
            block_on(state.owner_write(
                &headers(Some("http://127.0.0.1:3102"), Some("billing:owner:1")),
                "acme",
                None,
                br#"{"kind":"not_a_billing_write","values":["h001"],"now":1}"#,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn owner_write_rejects_transport_and_source_edges_exact() {
        let (state, fake) = state();
        let origin = Some("http://127.0.0.1:3102");
        let key = Some("billing:owner:1");
        let invalid = StatusCode::UNPROCESSABLE_ENTITY;

        assert_error(
            block_on(state.owner_write(&headers(origin, key), "acme", Some("x=1"), OWNER_BODY)),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.owner_write(
                &headers(origin, Some("short12")),
                "acme",
                None,
                OWNER_BODY,
            )),
            invalid,
            COMMAND_KEY_REQUIRED,
        );

        let mut plain = headers(origin, key);
        plain.insert("content-type", "text/plain".parse().unwrap());
        assert_error(
            block_on(state.owner_write(&plain, "acme", None, OWNER_BODY)),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.owner_write(
                &headers(origin, key),
                "acme",
                None,
                br#"{"kind":"increment_account_version","values":["h001"],"now":1,"extra":true}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.owner_write(
                &headers(origin, key),
                "acme",
                None,
                br#"{"kind":"increment_account_version","values":["h001"]}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());

        for data in [json!(["x"]), json!("x"), Value::Null] {
            let fake = Arc::new(ExecutingFake {
                data,
                ..ExecutingFake::ok()
            });
            let state = BillingAccessEventHttpState::new(vec![BillingAccessEventHttpTarget {
                host: "holding.erpxbrowser.test:3102".into(),
                holding_slug: "acme".into(),
                company_id: "acme-co".into(),
                origin: "http://127.0.0.1:3102".into(),
                backend: fake,
            }])
            .unwrap();
            assert_error(
                block_on(state.owner_write(&headers(origin, key), "acme", None, OWNER_BODY)),
                StatusCode::SERVICE_UNAVAILABLE,
                SOURCE_INVALID,
            );
        }
    }

    #[test]
    fn configuration_errors_pin_exact_code_and_message() {
        fn target(host: &str, slug: &str, origin: &str) -> BillingAccessEventHttpTarget {
            BillingAccessEventHttpTarget {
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
            let error = billing_access_event_router(targets).unwrap_err();
            assert_eq!((error.code, error.message), CONFIGURATION_INVALID);
        }
        assert!(billing_access_event_router(vec![valid()]).is_ok());
    }

    const ACCESS_ROUTE: &str = "/api/v1/holdings/acme/billing/evidence/access";
    const OWNER_ROUTE: &str = "/api/v1/holdings/acme/billing/owner-write";
    const HOST: &str = "holding.erpxbrowser.test:3102";
    const ORIGIN: &str = "http://127.0.0.1:3102";
    const APPEND_OK: &str = r#"{"context":{"companyId":"acme-co"},"data":{"ok":true}}"#;
    const OWNER_OK: &str = r#"{"context":{"companyId":"acme-co"},"data":{"affected":1}}"#;

    async fn serve_router(fake: Arc<dyn BillingAccessEventHttpBackend>) -> std::net::SocketAddr {
        let router = billing_access_event_router(vec![BillingAccessEventHttpTarget {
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
    async fn router_serves_both_routes_and_rejects_edges_exact() {
        let fake = Arc::new(ExecutingFake::ok());
        let addr = serve_router(fake.clone()).await;
        let body = std::str::from_utf8(BODY).unwrap();
        let owner_body = std::str::from_utf8(OWNER_BODY).unwrap();
        let key = Some("billing:access:1");

        let (status, head, text) =
            http_raw(addr, raw_post(ACCESS_ROUTE, Some(ORIGIN), key, body)).await;
        assert_eq!(status, 200);
        assert_eq!(text, APPEND_OK);
        assert!(
            head.to_ascii_lowercase()
                .contains("cache-control: private, no-store")
        );

        let (status, _, text) = http_raw(addr, raw_post(ACCESS_ROUTE, None, key, body)).await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));

        let (status, _, text) = http_raw(
            addr,
            raw_post(ACCESS_ROUTE, Some("https://evil.test"), key, body),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));

        let (status, _, text) = http_raw(
            addr,
            raw_post(
                OWNER_ROUTE,
                Some(ORIGIN),
                Some("billing:owner:1"),
                owner_body,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(text, OWNER_OK);

        let duplicate_origin = format!(
            "POST {ACCESS_ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nContent-Type: application/json\r\nOrigin: {ORIGIN}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: billing:access:1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (status, _, text) = http_raw(addr, duplicate_origin).await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        let oversized = "x".repeat(BODY_LIMIT + 1);
        let (status, _, text) =
            http_raw(addr, raw_post(ACCESS_ROUTE, Some(ORIGIN), key, &oversized)).await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        let get =
            format!("GET {ACCESS_ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n");
        let (status, _, text) = http_raw(addr, get).await;
        assert_eq!(status, 405);
        assert_eq!(text, "");

        let (status, _, text) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/acme/billing/unknown",
                Some(ORIGIN),
                key,
                body,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, "");

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "holding.erpxbrowser.test:3102:acme:billing-access-1:denied",
                "holding.erpxbrowser.test:3102:acme:increment_account_version:billing:owner:1:[\"h001\"]",
            ]
        );
    }
}
