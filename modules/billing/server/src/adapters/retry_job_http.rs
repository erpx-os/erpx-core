//! Owner-local HTTP ingress for the native Billing job retry command.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! Idempotency-Key, bounded exact JSON input and business-error mapping. The
//! Account/Platform session, current Holding authority and serializable
//! Control unit remain composition responsibilities supplied through the
//! backend trait.
use crate::domain::retry_job::RetryJob;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type BillingRetryJobHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BillingRetryJobHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: RetryJob,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingRetryJobHttpResponse {
    /// Exact `{ok:true}` command receipt.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

/// Composition owns the session, authority and serializable Control unit.
pub trait BillingRetryJobHttpBackend: Send + Sync {
    fn retry<'a>(
        &'a self,
        request: BillingRetryJobHttpRequest<'a>,
    ) -> BillingRetryJobHttpFuture<'a, BillingRetryJobHttpResponse>;
}

pub struct BillingRetryJobHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BillingRetryJobHttpBackend>,
}

pub struct BillingRetryJobHttpState {
    targets: BTreeMap<(String, String, String), BillingRetryJobHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingRetryJobHttpTarget,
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
    BusinessError::invalid("VALIDATION_FAILED", "Use a valid Billing retry request.")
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
        "BILLING_RETRY_SOURCE_INVALID",
        "The native Billing retry response is unavailable.",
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
struct RetryBody {
    job_id: String,
    reason: String,
}

impl BillingRetryJobHttpState {
    pub fn new(targets: Vec<BillingRetryJobHttpTarget>) -> Result<Self, BusinessError> {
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
                    "BILLING_RETRY_HTTP_CONFIGURATION_INVALID",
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
                if requested.is_some() {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "WORK_CONTEXT_CHANGED",
                        "Your work role changed. Reload and review before submitting.",
                    ));
                }
                if candidates.next().is_some() {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "WORK_COMPANY_REQUIRED",
                        "Select the Company before reading this Holding workspace.",
                    ));
                }
                target
            }
        };
        if unique_header(headers, "origin")?.is_none_or(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    pub async fn retry(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self.retry_inner(headers, holding_slug, query, body).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn retry_inner(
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
        let parsed = serde_json::from_slice::<RetryBody>(body).map_err(|_| request_invalid())?;
        let command = RetryJob {
            key: CommandKey::new(key)?,
            reason: parsed.reason,
            job_id: RecordId::new(parsed.job_id)?,
        };
        command.validate()?;
        let response = target
            .target
            .backend
            .retry(BillingRetryJobHttpRequest {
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

async fn retry_handler(
    State(state): State<Arc<BillingRetryJobHttpState>>,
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
        .retry(&headers, &holding_slug, query.as_deref(), &body)
        .await
}

pub fn billing_retry_job_router(
    targets: Vec<BillingRetryJobHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingRetryJobHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/jobs/retry",
            post(retry_handler),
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
        context: Value,
        error: Option<BusinessError>,
    }

    impl Fake {
        fn ok() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                data: json!({"ok": true}),
                context: json!({"companyId": "acme-co"}),
                error: None,
            }
        }

        fn failing(error: BusinessError) -> Self {
            Self {
                error: Some(error),
                ..Self::ok()
            }
        }

        fn with_data(data: Value) -> Self {
            Self { data, ..Self::ok() }
        }
    }

    impl BillingRetryJobHttpBackend for Fake {
        fn retry<'a>(
            &'a self,
            request: BillingRetryJobHttpRequest<'a>,
        ) -> BillingRetryJobHttpFuture<'a, BillingRetryJobHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.command.key.as_str(),
                    request.command.job_id.as_str(),
                    request.command.reason
                ));
                if let Some(error) = self.error.clone() {
                    return Err(error);
                }
                Ok(BillingRetryJobHttpResponse {
                    data: self.data.clone(),
                    context: self.context.clone(),
                })
            })
        }
    }

    const HOST: &str = "holding.erpxbrowser.test:3102";
    const ORIGIN: &str = "http://127.0.0.1:3102";
    const KEY: &str = "billing:retry:1";
    const ROUTE: &str = "/api/v1/holdings/acme/billing/jobs/retry";
    const SUCCESS: &str = r#"{"context":{"companyId":"acme-co"},"data":{"ok":true}}"#;
    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN_FORBIDDEN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");
    const COMMAND_KEY_REQUIRED: (&str, &str) = (
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    );
    const TRANSPORT_INVALID: (&str, &str) =
        ("VALIDATION_FAILED", "Use a valid Billing retry request.");
    const DOMAIN_INVALID: (&str, &str) = (
        "BILLING_REQUEST_INVALID",
        "Use one bounded Billing request.",
    );
    const IDENTIFIER_INVALID: (&str, &str) = (
        "INVALID_IDENTIFIER",
        "Use a nonempty identifier of at most 200 UTF-16 code units without control characters.",
    );
    const SOURCE_INVALID: (&str, &str) = (
        "BILLING_RETRY_SOURCE_INVALID",
        "The native Billing retry response is unavailable.",
    );
    const CONFIGURATION_INVALID: (&str, &str) = (
        "BILLING_RETRY_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    );

    fn target(backend: Arc<Fake>) -> BillingRetryJobHttpTarget {
        BillingRetryJobHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: ORIGIN.into(),
            backend,
        }
    }

    #[test]
    fn routes_by_context_company_and_rejects_closed() {
        fn company_headers(company: Option<&str>) -> HeaderMap {
            let mut headers = headers(Some(ORIGIN), None);
            if let Some(company) = company {
                headers.insert("x-erpx-context-company", company.parse().unwrap());
            }
            headers
        }
        let mut beta = target(Arc::new(Fake::ok()));
        beta.company_id = "beacon-co".into();
        let state =
            BillingRetryJobHttpState::new(vec![target(Arc::new(Fake::ok())), beta]).unwrap();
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
    fn single_target_rejects_mismatched_context_company_before_dispatch() {
        let (state, fake) = state();
        let mut mismatched = headers(Some(ORIGIN), Some(KEY));
        mismatched.insert("x-erpx-context-company", "other-co".parse().unwrap());
        assert_rejected(
            &state,
            &fake,
            &mismatched,
            "acme",
            None,
            BODY,
            StatusCode::CONFLICT,
            (
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            ),
        );
        let mut matching = headers(Some(ORIGIN), Some(KEY));
        matching.insert("x-erpx-context-company", "acme-co".parse().unwrap());
        let response = block_on(state.retry(&matching, "acme", None, BODY));
        let (status, text) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(text, SUCCESS);
        assert_eq!(fake.seen.lock().unwrap().len(), 1);
    }

    fn state_with(fake: Arc<Fake>) -> BillingRetryJobHttpState {
        BillingRetryJobHttpState::new(vec![target(fake)]).unwrap()
    }

    fn state() -> (BillingRetryJobHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake::ok());
        let state = state_with(fake.clone());
        (state, fake)
    }

    fn headers(origin: Option<&str>, key: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", HOST.parse().unwrap());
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

    #[allow(clippy::too_many_arguments)]
    fn assert_rejected(
        state: &BillingRetryJobHttpState,
        fake: &Fake,
        headers: &HeaderMap,
        slug: &str,
        query: Option<&str>,
        body: &[u8],
        status: StatusCode,
        error: (&str, &str),
    ) {
        let before = fake.seen.lock().unwrap().len();
        let response = block_on(state.retry(headers, slug, query, body));
        assert_secured(&response);
        let (actual_status, text) = body_of(response);
        assert_eq!(actual_status, status);
        assert_eq!(text, exact_error(error.0, error.1));
        assert_eq!(fake.seen.lock().unwrap().len(), before);
    }

    const BODY: &[u8] = br#"{"jobId":"job-1","reason":"Retry the reviewed Billing job"}"#;

    #[test]
    fn retry_forwards_exact_target_and_job() {
        let (state, fake) = state();
        let response = block_on(state.retry(&headers(Some(ORIGIN), Some(KEY)), "acme", None, BODY));
        assert_secured(&response);
        let (status, text) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(text, SUCCESS);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "holding.erpxbrowser.test:3102:acme:billing:retry:1:job-1:Retry the reviewed Billing job"
            ]
        );

        let mut absent_origin = headers(None, Some(KEY));
        absent_origin.insert(
            "content-type",
            "application/json; charset=utf-8".parse().unwrap(),
        );
        let response = block_on(state.retry(&absent_origin, "acme", None, BODY));
        assert_secured(&response);
        let (status, text) = body_of(response);
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));
        assert_eq!(fake.seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn transport_rejections_are_exact() {
        let (state, fake) = state();
        let good = headers(Some(ORIGIN), Some(KEY));
        let rejected = |headers: &HeaderMap,
                        slug: &str,
                        query: Option<&str>,
                        body: &[u8],
                        status: StatusCode,
                        error: (&str, &str)| {
            assert_rejected(&state, &fake, headers, slug, query, body, status, error);
        };

        rejected(
            &headers(Some("https://evil.test"), Some(KEY)),
            "acme",
            None,
            BODY,
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        rejected(&good, "other", None, BODY, StatusCode::NOT_FOUND, NOT_FOUND);
        rejected(
            &good,
            "acme",
            Some("x=1"),
            BODY,
            StatusCode::UNPROCESSABLE_ENTITY,
            TRANSPORT_INVALID,
        );

        let mut missing_host = headers(Some(ORIGIN), Some(KEY));
        let _ = missing_host.remove("host");
        rejected(
            &missing_host,
            "acme",
            None,
            BODY,
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );

        let mut bad_host = headers(Some(ORIGIN), Some(KEY));
        bad_host.insert("host", HeaderValue::from_bytes(&[0xff]).unwrap());
        rejected(
            &bad_host,
            "acme",
            None,
            BODY,
            StatusCode::UNPROCESSABLE_ENTITY,
            TRANSPORT_INVALID,
        );

        let mut duplicate_host = headers(Some(ORIGIN), Some(KEY));
        duplicate_host.append("host", HOST.parse().unwrap());
        rejected(
            &duplicate_host,
            "acme",
            None,
            BODY,
            StatusCode::UNPROCESSABLE_ENTITY,
            TRANSPORT_INVALID,
        );

        let mut duplicate_origin = headers(Some(ORIGIN), Some(KEY));
        duplicate_origin.append("origin", ORIGIN.parse().unwrap());
        rejected(
            &duplicate_origin,
            "acme",
            None,
            BODY,
            StatusCode::UNPROCESSABLE_ENTITY,
            TRANSPORT_INVALID,
        );

        let mut wrong_content_type = headers(Some(ORIGIN), Some(KEY));
        wrong_content_type.insert("content-type", "text/plain".parse().unwrap());
        rejected(
            &wrong_content_type,
            "acme",
            None,
            BODY,
            StatusCode::UNPROCESSABLE_ENTITY,
            TRANSPORT_INVALID,
        );

        let mut missing_content_type = headers(Some(ORIGIN), Some(KEY));
        let _ = missing_content_type.remove("content-type");
        rejected(
            &missing_content_type,
            "acme",
            None,
            BODY,
            StatusCode::UNPROCESSABLE_ENTITY,
            TRANSPORT_INVALID,
        );

        let mut duplicate_content_type = headers(Some(ORIGIN), Some(KEY));
        duplicate_content_type.append("content-type", "application/json".parse().unwrap());
        rejected(
            &duplicate_content_type,
            "acme",
            None,
            BODY,
            StatusCode::UNPROCESSABLE_ENTITY,
            TRANSPORT_INVALID,
        );
    }

    #[test]
    fn key_and_body_rejections_are_exact() {
        let (state, fake) = state();
        let good = headers(Some(ORIGIN), Some(KEY));
        let rejected = |headers: &HeaderMap, body: &[u8], error: (&str, &str)| {
            assert_rejected(
                &state,
                &fake,
                headers,
                "acme",
                None,
                body,
                StatusCode::UNPROCESSABLE_ENTITY,
                error,
            );
        };

        rejected(&headers(Some(ORIGIN), None), BODY, COMMAND_KEY_REQUIRED);
        rejected(&headers(Some(ORIGIN), Some("")), BODY, COMMAND_KEY_REQUIRED);
        rejected(
            &headers(Some(ORIGIN), Some("short12")),
            BODY,
            COMMAND_KEY_REQUIRED,
        );
        rejected(
            &headers(Some(ORIGIN), Some(&"k".repeat(181))),
            BODY,
            COMMAND_KEY_REQUIRED,
        );
        rejected(
            &headers(Some(ORIGIN), Some("billing:retry:!")),
            BODY,
            COMMAND_KEY_REQUIRED,
        );

        let mut duplicate_key = headers(Some(ORIGIN), Some(KEY));
        duplicate_key.append("idempotency-key", KEY.parse().unwrap());
        rejected(&duplicate_key, BODY, TRANSPORT_INVALID);

        let oversized = vec![b'x'; BODY_LIMIT + 1];
        rejected(&good, &oversized, TRANSPORT_INVALID);
        rejected(&good, b"{", TRANSPORT_INVALID);
        rejected(&good, br#"{"jobId":"job-1"}"#, TRANSPORT_INVALID);
        rejected(
            &good,
            br#"{"reason":"Retry the reviewed Billing job"}"#,
            TRANSPORT_INVALID,
        );
        rejected(
            &good,
            br#"{"jobId":"job-1","reason":"Retry the reviewed Billing job","extra":true}"#,
            TRANSPORT_INVALID,
        );
        rejected(
            &good,
            br#"{"jobId":1,"reason":"Retry the reviewed Billing job"}"#,
            TRANSPORT_INVALID,
        );
        rejected(&good, br#"{"jobId":"job-1","reason":1}"#, TRANSPORT_INVALID);
        rejected(
            &good,
            br#"{"jobId":"job-1","reason":"Retry the reviewed Billing job"}x"#,
            TRANSPORT_INVALID,
        );
    }

    #[test]
    fn domain_validation_rejections_are_exact() {
        let (state, fake) = state();
        let good = headers(Some(ORIGIN), Some(KEY));
        let rejected = |body: &[u8], error: (&str, &str)| {
            assert_rejected(
                &state,
                &fake,
                &good,
                "acme",
                None,
                body,
                StatusCode::UNPROCESSABLE_ENTITY,
                error,
            );
        };

        rejected(br#"{"jobId":"job-1","reason":"ab"}"#, DOMAIN_INVALID);
        rejected(br#"{"jobId":"job-1","reason":"   "}"#, DOMAIN_INVALID);
        rejected(
            br#"{"jobId":"job-1","reason":"bad\u0001reason"}"#,
            DOMAIN_INVALID,
        );
        let long_reason = format!(r#"{{"jobId":"job-1","reason":"{}"}}"#, "x".repeat(1_001));
        rejected(long_reason.as_bytes(), DOMAIN_INVALID);
        rejected(
            br#"{"jobId":"","reason":"Retry the reviewed Billing job"}"#,
            IDENTIFIER_INVALID,
        );
        let long_job = format!(
            r#"{{"jobId":"{}","reason":"Retry the reviewed Billing job"}}"#,
            "j".repeat(201)
        );
        rejected(long_job.as_bytes(), IDENTIFIER_INVALID);
        rejected(
            br#"{"jobId":"job\u00011","reason":"Retry the reviewed Billing job"}"#,
            IDENTIFIER_INVALID,
        );

        // Newlines are the one legal control class in a reason.
        let response = block_on(state.retry(
            &good,
            "acme",
            None,
            br#"{"jobId":"job-1","reason":"first line\nsecond line"}"#,
        ));
        let (status, text) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(text, SUCCESS);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["holding.erpxbrowser.test:3102:acme:billing:retry:1:job-1:first line\nsecond line"]
        );
    }

    #[test]
    fn backend_errors_map_to_exact_status_and_body() {
        for (error, status, code, message) in [
            (
                BusinessError::new(FailureKind::NotFound, "JOB_MISSING", "Job not found."),
                StatusCode::NOT_FOUND,
                "JOB_MISSING",
                "Job not found.",
            ),
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "MANUAL_RECONCILIATION_REQUIRED",
                    "Reconcile the ambiguous Stripe operation before retrying. Do not create another invoice.",
                ),
                StatusCode::CONFLICT,
                "MANUAL_RECONCILIATION_REQUIRED",
                "Reconcile the ambiguous Stripe operation before retrying. Do not create another invoice.",
            ),
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "ACCOUNT_REQUIRED",
                    "Enroll this Holding before changing billing costs.",
                ),
                StatusCode::CONFLICT,
                "ACCOUNT_REQUIRED",
                "Enroll this Holding before changing billing costs.",
            ),
            (
                BusinessError::new(
                    FailureKind::Forbidden,
                    "BILLING_SCOPE_REQUIRED",
                    "Choose the current authorized Company workspace.",
                ),
                StatusCode::FORBIDDEN,
                "BILLING_SCOPE_REQUIRED",
                "Choose the current authorized Company workspace.",
            ),
            (
                BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in to continue.",
                ),
                StatusCode::UNAUTHORIZED,
                "UNAUTHENTICATED",
                "Sign in to continue.",
            ),
            (
                BusinessError::invalid("EXAMPLE_INVALID", "Example invalid."),
                StatusCode::UNPROCESSABLE_ENTITY,
                "EXAMPLE_INVALID",
                "Example invalid.",
            ),
            (
                BusinessError::new(
                    FailureKind::Unavailable,
                    "BILLING_RETRY_UNAVAILABLE",
                    "The Billing retry is unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
                "BILLING_RETRY_UNAVAILABLE",
                "The Billing retry is unavailable.",
            ),
        ] {
            let fake = Arc::new(Fake::failing(error));
            let state = state_with(fake.clone());
            let response =
                block_on(state.retry(&headers(Some(ORIGIN), Some(KEY)), "acme", None, BODY));
            assert_secured(&response);
            let (actual_status, text) = body_of(response);
            assert_eq!(actual_status, status);
            assert_eq!(text, exact_error(code, message));
            assert_eq!(fake.seen.lock().unwrap().len(), 1);
        }
    }

    #[test]
    fn backend_non_ok_data_is_source_invalid_exact() {
        for data in [
            json!({"ok": false}),
            json!({"ok": true, "extra": 1}),
            json!(null),
        ] {
            let fake = Arc::new(Fake::with_data(data));
            let state = state_with(fake.clone());
            let response =
                block_on(state.retry(&headers(Some(ORIGIN), Some(KEY)), "acme", None, BODY));
            assert_secured(&response);
            let (status, text) = body_of(response);
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(text, exact_error(SOURCE_INVALID.0, SOURCE_INVALID.1));
            assert_eq!(fake.seen.lock().unwrap().len(), 1);
        }
    }

    #[test]
    fn configuration_rejected_exact() {
        let fake = Arc::new(Fake::ok());
        let mut invalid: Vec<BillingRetryJobHttpTarget> = Vec::new();
        let mut t = target(fake.clone());
        t.host = String::new();
        invalid.push(t);
        let mut t = target(fake.clone());
        t.holding_slug = String::new();
        invalid.push(t);
        let mut t = target(fake.clone());
        t.holding_slug = "Acme".into();
        invalid.push(t);
        let mut t = target(fake.clone());
        t.holding_slug = "a".repeat(129);
        invalid.push(t);
        let mut t = target(fake.clone());
        t.holding_slug = "acme.test".into();
        invalid.push(t);
        for origin in [
            "https://acme.example.test/path",
            "https://acme.example.test:3102",
            "http://127.0.0.1",
            "https://",
            "acme.example.test",
        ] {
            let mut t = target(fake.clone());
            t.origin = origin.into();
            invalid.push(t);
        }
        for t in invalid {
            let error = BillingRetryJobHttpState::new(vec![t]).err().unwrap();
            assert_eq!(error.code, CONFIGURATION_INVALID.0);
            assert_eq!(error.message, CONFIGURATION_INVALID.1);
        }

        let duplicate =
            BillingRetryJobHttpState::new(vec![target(fake.clone()), target(fake.clone())])
                .err()
                .unwrap();
        assert_eq!(duplicate.code, CONFIGURATION_INVALID.0);
        assert_eq!(duplicate.message, CONFIGURATION_INVALID.1);

        let router_error =
            billing_retry_job_router(vec![target(fake.clone()), target(fake.clone())])
                .err()
                .unwrap();
        assert_eq!(router_error.code, CONFIGURATION_INVALID.0);
        assert_eq!(router_error.message, CONFIGURATION_INVALID.1);
        assert!(billing_retry_job_router(vec![target(fake)]).is_ok());
    }

    #[tokio::test]
    async fn handler_serves_success_and_rejects_query_and_oversized_exact() {
        use erpx_platform_runtime_server::public::http_support::body::Body;

        let (state, fake) = state();
        let state = Arc::new(state);

        fn request(uri: &str, body: &[u8]) -> Request {
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("host", HOST)
                .header("origin", ORIGIN)
                .header("idempotency-key", KEY)
                .header("content-type", "application/json")
                .body(Body::from(body.to_vec()))
                .unwrap()
        }

        async fn body_text(response: Response) -> (StatusCode, String) {
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
            (status, String::from_utf8(bytes.to_vec()).unwrap())
        }

        let response = retry_handler(
            State(state.clone()),
            Path("acme".into()),
            request(ROUTE, BODY),
        )
        .await;
        assert_secured(&response);
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(text, SUCCESS);

        let response = retry_handler(
            State(state.clone()),
            Path("acme".into()),
            request(&format!("{ROUTE}?x=1"), BODY),
        )
        .await;
        assert_secured(&response);
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(text, exact_error(TRANSPORT_INVALID.0, TRANSPORT_INVALID.1));

        let oversized = vec![b'x'; BODY_LIMIT + 1];
        let response = retry_handler(
            State(state),
            Path("acme".into()),
            request(ROUTE, &oversized),
        )
        .await;
        assert_secured(&response);
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(text, exact_error(TRANSPORT_INVALID.0, TRANSPORT_INVALID.1));
        assert_eq!(fake.seen.lock().unwrap().len(), 1);
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let router = billing_retry_job_router(vec![target(fake)]).unwrap();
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
    async fn router_serves_exact_route_and_rejects_edges() {
        let fake = Arc::new(Fake::ok());
        let addr = serve_router(fake.clone()).await;
        let body = std::str::from_utf8(BODY).unwrap();

        let (status, head, text) =
            http_raw(addr, raw_post(ROUTE, Some(ORIGIN), Some(KEY), body)).await;
        assert_eq!(status, 200);
        assert_eq!(text, SUCCESS);
        let head = head.to_ascii_lowercase();
        assert!(head.contains("content-type: application/json"), "{head}");
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");

        let (status, _, text) = http_raw(
            addr,
            raw_post(&format!("{ROUTE}?x=1"), Some(ORIGIN), Some(KEY), body),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(TRANSPORT_INVALID.0, TRANSPORT_INVALID.1));

        let (status, _, text) = http_raw(
            addr,
            raw_post(ROUTE, Some("https://evil.test"), Some(KEY), body),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));

        let (status, _, text) = http_raw(addr, raw_post(ROUTE, Some(ORIGIN), None, body)).await;
        assert_eq!(status, 422);
        assert_eq!(
            text,
            exact_error(COMMAND_KEY_REQUIRED.0, COMMAND_KEY_REQUIRED.1)
        );

        let duplicate_origin = format!(
            "POST {ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nContent-Type: application/json\r\nOrigin: {ORIGIN}\r\nOrigin: {ORIGIN}\r\nIdempotency-Key: {KEY}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (status, _, text) = http_raw(addr, duplicate_origin).await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(TRANSPORT_INVALID.0, TRANSPORT_INVALID.1));

        let (status, _, _) = http_raw(
            addr,
            format!(
                "GET {ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(status, 405);

        let (status, _, _) = http_raw(
            addr,
            raw_post(&format!("{ROUTE}-typo"), Some(ORIGIN), Some(KEY), body),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(fake.seen.lock().unwrap().len(), 1);
    }
}
