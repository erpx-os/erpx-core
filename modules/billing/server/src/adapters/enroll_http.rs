//! Owner-local HTTP ingress for the native `enroll` command.
//!
//! `enroll` is a Holding-owner action in the retained command: the
//! application gate is `require_target_command` (see
//! `application/enroll.rs`), the same gate its native enrollment siblings
//! (`change-plan`, `cancel-hosted`, `withdraw`) use. This module is
//! transport facts only: registered Host/Holding target, exact origin,
//! Idempotency-Key, bounded exact JSON input and business-error mapping.
//! Composition supplies the session, authority, serializable Control unit
//! and real Stripe ports (customer mint and legacy subscription history)
//! through the backend trait.
use crate::domain::enroll::Enroll;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type BillingEnrollHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BillingEnrollHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: Enroll,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingEnrollHttpResponse {
    /// Exact `{ok:true}` command receipt.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

/// Composition owns the session, authority and serializable Control unit.
pub trait BillingEnrollHttpBackend: Send + Sync {
    fn enroll<'a>(
        &'a self,
        request: BillingEnrollHttpRequest<'a>,
    ) -> BillingEnrollHttpFuture<'a, BillingEnrollHttpResponse>;
}

pub struct BillingEnrollHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BillingEnrollHttpBackend>,
}

pub struct BillingEnrollHttpState {
    targets: BTreeMap<(String, String, String), BillingEnrollHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingEnrollHttpTarget,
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
    BusinessError::invalid("VALIDATION_FAILED", "Use a valid enrollment request.")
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
        "BILLING_ENROLL_SOURCE_INVALID",
        "The native enrollment response is unavailable.",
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
struct EnrollBody {
    version: i64,
    reason: String,
    plan_id: Option<String>,
}

impl BillingEnrollHttpState {
    pub fn new(targets: Vec<BillingEnrollHttpTarget>) -> Result<Self, BusinessError> {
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
                    "BILLING_ENROLL_HTTP_CONFIGURATION_INVALID",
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

    pub async fn enroll(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self.enroll_inner(headers, holding_slug, query, body).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn enroll_inner(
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
        let parsed = serde_json::from_slice::<EnrollBody>(body).map_err(|_| request_invalid())?;
        let command = Enroll {
            key: CommandKey::new(key)?,
            expected_version: parsed.version,
            reason: parsed.reason,
            plan_id: parsed.plan_id,
        };
        command.validate()?;
        let response = target
            .target
            .backend
            .enroll(BillingEnrollHttpRequest {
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

async fn enroll_handler(
    State(state): State<Arc<BillingEnrollHttpState>>,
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
        .enroll(&headers, &holding_slug, query.as_deref(), &body)
        .await
}

pub fn billing_enroll_router(
    targets: Vec<BillingEnrollHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingEnrollHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/hosted/enroll",
            post(enroll_handler),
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
        fail: Option<BusinessError>,
    }

    impl BillingEnrollHttpBackend for Fake {
        fn enroll<'a>(
            &'a self,
            request: BillingEnrollHttpRequest<'a>,
        ) -> BillingEnrollHttpFuture<'a, BillingEnrollHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.command.plan_id.as_deref().unwrap_or("missing"),
                    request.command.expected_version,
                    request.command.key.as_str()
                ));
                if let Some(error) = self.fail.clone() {
                    return Err(error);
                }
                Ok(BillingEnrollHttpResponse {
                    data: self.data.clone(),
                    context: json!({"companyId": "acme-co"}),
                })
            })
        }
    }

    #[test]
    fn routes_by_context_company_and_rejects_closed() {
        fn company_target(company_id: &str) -> BillingEnrollHttpTarget {
            BillingEnrollHttpTarget {
                host: "holding.erpxbrowser.test:3102".into(),
                holding_slug: "acme".into(),
                company_id: company_id.into(),
                origin: "http://127.0.0.1:3102".into(),
                backend: Arc::new(Fake {
                    seen: Mutex::new(Vec::new()),
                    data: json!({"ok": true}),
                    fail: None,
                }),
            }
        }
        fn company_headers(company: Option<&str>) -> HeaderMap {
            let mut headers = headers(Some("http://127.0.0.1:3102"), None);
            if let Some(company) = company {
                headers.insert("x-erpx-context-company", company.parse().unwrap());
            }
            headers
        }
        let state = BillingEnrollHttpState::new(vec![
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

    fn state_with(
        data: Value,
        fail: Option<BusinessError>,
    ) -> (BillingEnrollHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            data,
            fail,
        });
        let state = BillingEnrollHttpState::new(vec![BillingEnrollHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        (state, fake)
    }

    fn state() -> (BillingEnrollHttpState, Arc<Fake>) {
        state_with(json!({"ok": true}), None)
    }

    fn target(host: &str, slug: &str, origin: &str) -> BillingEnrollHttpTarget {
        BillingEnrollHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            company_id: "acme-co".into(),
            origin: origin.into(),
            backend: Arc::new(Fake {
                seen: Mutex::new(Vec::new()),
                data: json!({"ok": true}),
                fail: None,
            }),
        }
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

    const BODY: &[u8] =
        br#"{"version":0,"reason":"Start hosted support","planId":"standard"}"#;

    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN_FORBIDDEN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");
    const REQUEST_INVALID: (&str, &str) =
        ("VALIDATION_FAILED", "Use a valid enrollment request.");
    const DOMAIN_INVALID: (&str, &str) = (
        "BILLING_REQUEST_INVALID",
        "Use one bounded Billing request.",
    );
    const PLAN_REQUIRED: (&str, &str) = ("PLAN_REQUIRED", "Choose a Support plan.");
    const COMMAND_KEY_REQUIRED: (&str, &str) = (
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    );
    const SOURCE_INVALID: (&str, &str) = (
        "BILLING_ENROLL_SOURCE_INVALID",
        "The native enrollment response is unavailable.",
    );
    const CONFIGURATION_INVALID: (&str, &str) = (
        "BILLING_ENROLL_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    );
    const SUCCESS: &str = r#"{"context":{"companyId":"acme-co"},"data":{"ok":true}}"#;
    const ROUTE: &str = "/api/v1/holdings/acme/billing/hosted/enroll";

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

    fn assert_success(response: Response) {
        assert_secured(&response);
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, SUCCESS);
    }

    fn default_headers() -> HeaderMap {
        headers(
            Some("http://127.0.0.1:3102"),
            Some("billing:enroll:1"),
        )
    }

    #[test]
    fn enroll_forwards_exact_command_and_success_bytes() {
        let (state1, fake) = state();
        assert_success(block_on(state1.enroll(
            &default_headers(),
            "acme",
            None,
            BODY,
        )));
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["holding.erpxbrowser.test:3102:acme:standard:0:billing:enroll:1"]
        );

        let (state2, fake2) = state();
        assert_error(
            block_on(state2.enroll(
                &headers(None, Some("billing:enroll:1")),
                "acme",
                None,
                BODY,
            )),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        let mut bounded = default_headers();
        bounded.insert(
            "content-type",
            "application/json; charset=utf-8".parse().unwrap(),
        );
        assert_success(block_on(state2.enroll(&bounded, "acme", None, BODY)));
        assert_eq!(fake2.seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn rejects_origin_holding_and_host_edges_exact() {
        let (state, fake) = state();
        assert_error(
            block_on(state.enroll(
                &headers(Some("https://evil.test"), Some("billing:enroll:1")),
                "acme",
                None,
                BODY,
            )),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert_error(
            block_on(state.enroll(&default_headers(), "other", None, BODY)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );

        let mut no_host = default_headers();
        no_host.remove("host");
        assert_error(
            block_on(state.enroll(&no_host, "acme", None, BODY)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );

        let mut duplicate_host = default_headers();
        duplicate_host.append("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        assert_error(
            block_on(state.enroll(&duplicate_host, "acme", None, BODY)),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );

        let mut duplicate_origin = default_headers();
        duplicate_origin.append("origin", "http://127.0.0.1:3102".parse().unwrap());
        assert_error(
            block_on(state.enroll(&duplicate_origin, "acme", None, BODY)),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }
    #[test]
    fn rejects_query_content_type_and_key_edges_exact() {
        let (state, fake) = state();
        assert_error(
            block_on(state.enroll(&default_headers(), "acme", Some("x=1"), BODY)),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );

        let mut plain = default_headers();
        plain.insert("content-type", "text/plain".parse().unwrap());
        assert_error(
            block_on(state.enroll(&plain, "acme", None, BODY)),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );

        let mut no_content_type = default_headers();
        no_content_type.remove("content-type");
        assert_error(
            block_on(state.enroll(&no_content_type, "acme", None, BODY)),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );

        let mut duplicate_content_type = default_headers();
        duplicate_content_type.append("content-type", "application/json".parse().unwrap());
        assert_error(
            block_on(state.enroll(&duplicate_content_type, "acme", None, BODY)),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );

        for key in [None, Some(""), Some("short"), Some("billing rate 1")] {
            assert_error(
                block_on(state.enroll(
                    &headers(Some("http://127.0.0.1:3102"), key),
                    "acme",
                    None,
                    BODY,
                )),
                StatusCode::UNPROCESSABLE_ENTITY,
                COMMAND_KEY_REQUIRED,
            );
        }

        let mut duplicate_key = default_headers();
        duplicate_key.append(
            "idempotency-key",
            "billing:enroll:1".parse().unwrap(),
        );
        assert_error(
            block_on(state.enroll(&duplicate_key, "acme", None, BODY)),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn rejects_body_edges_exact() {
        let (state, fake) = state();
        for body in [
            &br#"{"version":0,"reason":"Start hosted support","planId":"standard","extra":true}"#[..],
            br#"{"version":0,"reason":"Start hosted support","planId":"standard""#,
            br#"{"version":"0","reason":"Start hosted support","planId":"standard"}"#,
            br#"{"version":1.5,"reason":"Start hosted support","planId":"standard"}"#,
        ] {
            assert_error(
                block_on(state.enroll(&default_headers(), "acme", None, body)),
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            );
        }
        for body in [
            &br#"{"version":-1,"reason":"Start hosted support","planId":"standard"}"#[..],
            br#"{"version":0,"reason":"ab","planId":"standard"}"#,
            br#"{"version":0,"reason":"Bad\u0001reason here","planId":"standard"}"#,
        ] {
            assert_error(
                block_on(state.enroll(&default_headers(), "acme", None, body)),
                StatusCode::UNPROCESSABLE_ENTITY,
                DOMAIN_INVALID,
            );
        }
        // The retained TS command names a missing or unknown plan as a
        // conflict, not a transport validation failure; the native domain
        // keeps that code.
        for body in [
            &br#"{"version":0,"reason":"Start hosted support"}"#[..],
            br#"{"version":0,"reason":"Start hosted support","planId":"enterprise"}"#,
            br#"{"version":0,"reason":"Start hosted support","planId":null}"#,
        ] {
            assert_error(
                block_on(state.enroll(&default_headers(), "acme", None, body)),
                StatusCode::CONFLICT,
                PLAN_REQUIRED,
            );
        }

        let oversize = format!(
            "{{\"version\":0,\"reason\":\"{}\",\"planId\":\"standard\"}}",
            "a".repeat(9_000)
        );
        assert_error(
            block_on(state.enroll(&default_headers(), "acme", None, oversize.as_bytes())),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }
    #[test]
    fn backend_errors_map_exact_and_source_mismatch_is_unavailable() {
        for (kind, status) in [
            (FailureKind::InvalidInput, StatusCode::UNPROCESSABLE_ENTITY),
            (FailureKind::Unauthenticated, StatusCode::UNAUTHORIZED),
            (FailureKind::Forbidden, StatusCode::FORBIDDEN),
            (FailureKind::NotFound, StatusCode::NOT_FOUND),
            (FailureKind::Conflict, StatusCode::CONFLICT),
            (FailureKind::Unavailable, StatusCode::SERVICE_UNAVAILABLE),
        ] {
            let (state, _) = state_with(
                json!({"ok": true}),
                Some(BusinessError::new(kind, "BACKEND_X", "Backend failed.")),
            );
            assert_error(
                block_on(state.enroll(&default_headers(), "acme", None, BODY)),
                status,
                ("BACKEND_X", "Backend failed."),
            );
        }

        for data in [json!({"ok": false}), json!({"ok": true, "extra": 1})] {
            let (state, _) = state_with(data, None);
            assert_error(
                block_on(state.enroll(&default_headers(), "acme", None, BODY)),
                StatusCode::SERVICE_UNAVAILABLE,
                SOURCE_INVALID,
            );
        }
    }

    #[test]
    fn configuration_errors_pin_exact_code_and_message() {
        let slug_too_long = "a".repeat(129);
        for invalid in [
            target("", "acme", "https://acme.example.test"),
            target("acme.example.test", "", "https://acme.example.test"),
            target(
                "acme.example.test",
                &slug_too_long,
                "https://acme.example.test",
            ),
            target("acme.example.test", "Acme", "https://acme.example.test"),
            target("acme.example.test", "acme!", "https://acme.example.test"),
            target(
                "acme.example.test",
                "acme",
                "https://acme.example.test:3102",
            ),
            target(
                "acme.example.test",
                "acme",
                "https://acme.example.test/path",
            ),
            target("acme.example.test", "acme", "http://acme.example.test"),
        ] {
            let error = match BillingEnrollHttpState::new(vec![invalid]) {
                Ok(_) => panic!("invalid target configuration must fail"),
                Err(error) => error,
            };
            assert_eq!(error.code, CONFIGURATION_INVALID.0);
            assert_eq!(error.message, CONFIGURATION_INVALID.1);
        }

        let duplicate = billing_enroll_router(vec![
            target("acme.example.test", "acme", "https://acme.example.test"),
            target("acme.example.test", "acme", "https://acme.example.test"),
        ])
        .unwrap_err();
        assert_eq!(duplicate.code, CONFIGURATION_INVALID.0);
        assert_eq!(duplicate.message, CONFIGURATION_INVALID.1);
        assert!(
            billing_enroll_router(vec![target(
                "acme.example.test",
                "acme",
                "https://acme.example.test"
            )])
            .is_ok()
        );
        assert!(billing_enroll_router(vec![]).is_ok());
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

    #[tokio::test]
    async fn router_serves_post_and_rejects_edges_exact() {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            data: json!({"ok": true}),
            fail: None,
        });
        let router = billing_enroll_router(vec![BillingEnrollHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });

        let post = format!(
            "POST {ROUTE} HTTP/1.1\r\nHost: holding.erpxbrowser.test:3102\r\nOrigin: http://127.0.0.1:3102\r\nIdempotency-Key: billing:enroll:1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            BODY.len(),
            String::from_utf8_lossy(BODY)
        );
        let (status, head, text) = http_raw(addr, post.clone()).await;
        assert_eq!(status, 200);
        assert_eq!(text, SUCCESS);
        let head = head.to_ascii_lowercase();
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("content-type: application/json"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["holding.erpxbrowser.test:3102:acme:standard:0:billing:enroll:1"]
        );

        let wrong_origin = post.replacen(
            "Origin: http://127.0.0.1:3102",
            "Origin: https://evil.test",
            1,
        );
        let (status, _, text) = http_raw(addr, wrong_origin).await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));

        let get = format!(
            "GET {ROUTE} HTTP/1.1\r\nHost: holding.erpxbrowser.test:3102\r\nConnection: close\r\n\r\n"
        );
        let (status, _, text) = http_raw(addr, get).await;
        assert_eq!(status, 405);
        assert_eq!(text, "");

        let unknown = "GET /api/v1/holdings/acme/billing/unknown HTTP/1.1\r\nHost: holding.erpxbrowser.test:3102\r\nConnection: close\r\n\r\n".to_string();
        let (status, _, text) = http_raw(addr, unknown).await;
        assert_eq!(status, 404);
        assert_eq!(text, "");
    }
}
