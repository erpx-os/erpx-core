//! Owner-local HTTP ingress for the native `approve-target-rollout` command.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! Idempotency-Key, bounded exact JSON input and business-error mapping. The
//! Account/Platform session, current Holding authority, trusted Beta storage
//! limit and serializable Control unit remain composition responsibilities
//! supplied through the backend trait.
use crate::domain::target_evidence_command::{ApproveTargetRollout, BillingTargetEvidenceCommand};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type BillingTargetRolloutHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BillingTargetRolloutHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: BillingTargetEvidenceCommand,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingTargetRolloutHttpResponse {
    /// Exact `{ok:true}` command receipt.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

/// Composition owns the session, authority, trusted storage limit and unit.
pub trait BillingTargetRolloutHttpBackend: Send + Sync {
    fn approve<'a>(
        &'a self,
        request: BillingTargetRolloutHttpRequest<'a>,
    ) -> BillingTargetRolloutHttpFuture<'a, BillingTargetRolloutHttpResponse>;
}

pub struct BillingTargetRolloutHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BillingTargetRolloutHttpBackend>,
}

pub struct BillingTargetRolloutHttpState {
    targets: BTreeMap<(String, String, String), BillingTargetRolloutHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingTargetRolloutHttpTarget,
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
    BusinessError::invalid("VALIDATION_FAILED", "Use a valid rollout approval request.")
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
        "BILLING_TARGET_ROLLOUT_SOURCE_INVALID",
        "The native rollout approval response is unavailable.",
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
struct ApproveBody {
    version: i64,
    reason: String,
    target_month: String,
    minimum_margin_bps: i64,
}

impl BillingTargetRolloutHttpState {
    pub fn new(targets: Vec<BillingTargetRolloutHttpTarget>) -> Result<Self, BusinessError> {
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
                    "BILLING_TARGET_ROLLOUT_HTTP_CONFIGURATION_INVALID",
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

    pub async fn approve(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self.approve_inner(headers, holding_slug, query, body).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn approve_inner(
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
        let parsed = serde_json::from_slice::<ApproveBody>(body).map_err(|_| request_invalid())?;
        let command = BillingTargetEvidenceCommand::Rollout(ApproveTargetRollout {
            key: CommandKey::new(key)?,
            expected_version: parsed.version,
            reason: parsed.reason,
            target_month: parsed.target_month,
            minimum_margin_bps: parsed.minimum_margin_bps,
        });
        command.validate()?;
        let response = target
            .target
            .backend
            .approve(BillingTargetRolloutHttpRequest {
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

async fn approve_handler(
    State(state): State<Arc<BillingTargetRolloutHttpState>>,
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
        .approve(&headers, &holding_slug, query.as_deref(), &body)
        .await
}

pub fn billing_target_rollout_router(
    targets: Vec<BillingTargetRolloutHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingTargetRolloutHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/target/rollout/approve",
            post(approve_handler),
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
        error: Option<BusinessError>,
    }

    impl Fake {
        fn ok() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                data: json!({"ok": true}),
                error: None,
            }
        }
    }

    impl BillingTargetRolloutHttpBackend for Fake {
        fn approve<'a>(
            &'a self,
            request: BillingTargetRolloutHttpRequest<'a>,
        ) -> BillingTargetRolloutHttpFuture<'a, BillingTargetRolloutHttpResponse> {
            Box::pin(async move {
                let (month, margin) = match &request.command {
                    BillingTargetEvidenceCommand::Rollout(command) => {
                        (command.target_month.as_str(), command.minimum_margin_bps)
                    }
                    _ => unreachable!("rollout ingress builds only the rollout command"),
                };
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}:{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.command.action(),
                    request.command.expected_version(),
                    request.command.key().as_str(),
                    month,
                    margin
                ));
                if let Some(error) = self.error.clone() {
                    return Err(error);
                }
                Ok(BillingTargetRolloutHttpResponse {
                    data: self.data.clone(),
                    context: json!({"companyId": "acme-co"}),
                })
            })
        }
    }

    const HOST: &str = "holding.erpxbrowser.test:3102";
    const ORIGIN: &str = "http://127.0.0.1:3102";
    const KEY: &str = "billing:rollout:1";

    fn target(backend: Arc<Fake>) -> BillingTargetRolloutHttpTarget {
        BillingTargetRolloutHttpTarget {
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
            BillingTargetRolloutHttpState::new(vec![target(Arc::new(Fake::ok())), beta]).unwrap();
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

    fn state_with(fake: Arc<Fake>) -> BillingTargetRolloutHttpState {
        BillingTargetRolloutHttpState::new(vec![target(fake)]).unwrap()
    }

    fn state() -> (BillingTargetRolloutHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake::ok());
        (state_with(fake.clone()), fake)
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

    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN_FORBIDDEN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");
    const COMMAND_KEY_REQUIRED: (&str, &str) = (
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    );
    const REQUEST_INVALID: (&str, &str) = (
        "VALIDATION_FAILED",
        "Use a valid rollout approval request.",
    );
    const SOURCE_INVALID: (&str, &str) = (
        "BILLING_TARGET_ROLLOUT_SOURCE_INVALID",
        "The native rollout approval response is unavailable.",
    );
    const CONFIGURATION_INVALID: (&str, &str) = (
        "BILLING_TARGET_ROLLOUT_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    );
    const ROLLOUT_REVIEW_REQUIRED: (&str, &str) = (
        "ROLLOUT_REVIEW_REQUIRED",
        "Future month and required gross-margin threshold are required.",
    );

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

    const OK_BODY: &str = r#"{"context":{"companyId":"acme-co"},"data":{"ok":true}}"#;
    const BODY: &[u8] = br#"{"version":2,"reason":"Approved rollout after two shadow cycles","targetMonth":"2026-12","minimumMarginBps":5000}"#;

    #[test]
    fn approve_forwards_exact_command_and_target() {
        let (state, fake) = state();
        let response = block_on(state.approve(&headers(Some(ORIGIN), Some(KEY)), "acme", None, BODY));
        assert_secured(&response);
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, OK_BODY);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [format!("{HOST}:acme:approve-target-rollout:2:{KEY}:2026-12:5000")]
        );
    }

    #[test]
    fn approve_without_origin_is_rejected() {
        let (state, fake) = state();
        assert_error(
            block_on(state.approve(&headers(None, Some(KEY)), "acme", None, BODY)),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn rejects_wrong_origin_unknown_holding_key_and_body() {
        let (state, _) = state();
        assert_error(
            block_on(state.approve(
                &headers(Some("https://evil.test"), Some(KEY)),
                "acme",
                None,
                BODY,
            )),
            StatusCode::FORBIDDEN,
            ORIGIN_FORBIDDEN,
        );
        assert_error(
            block_on(state.approve(&headers(Some(ORIGIN), Some(KEY)), "other", None, BODY)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        assert_error(
            block_on(state.approve(&headers(Some(ORIGIN), None), "acme", None, BODY)),
            StatusCode::UNPROCESSABLE_ENTITY,
            COMMAND_KEY_REQUIRED,
        );
        assert_error(
            block_on(state.approve(
                &headers(Some(ORIGIN), Some(KEY)),
                "acme",
                None,
                br#"{"version":2,"reason":"Approved rollout","targetMonth":"2026-12","minimumMarginBps":5000,"extra":true}"#,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.approve(
                &headers(Some(ORIGIN), Some(KEY)),
                "acme",
                Some("debug=1"),
                BODY,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
    }

    #[test]
    fn rejects_missing_host_bad_content_type_and_bad_keys() {
        let (state, _) = state();
        let mut no_host = headers(Some(ORIGIN), Some(KEY));
        no_host.remove("host");
        assert_error(
            block_on(state.approve(&no_host, "acme", None, BODY)),
            StatusCode::NOT_FOUND,
            NOT_FOUND,
        );
        let mut wrong_type = headers(Some(ORIGIN), Some(KEY));
        wrong_type.insert("content-type", "text/plain".parse().unwrap());
        assert_error(
            block_on(state.approve(&wrong_type, "acme", None, BODY)),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        for key in ["short", "billing rollout 1", ""] {
            assert_error(
                block_on(state.approve(
                    &headers(Some(ORIGIN), Some(key)),
                    "acme",
                    None,
                    BODY,
                )),
                StatusCode::UNPROCESSABLE_ENTITY,
                COMMAND_KEY_REQUIRED,
            );
        }
        let mut duplicate = headers(Some(ORIGIN), Some(KEY));
        duplicate.append("idempotency-key", KEY.parse().unwrap());
        assert_error(
            block_on(state.approve(&duplicate, "acme", None, BODY)),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
    }

    #[test]
    fn rejects_malformed_missing_oversized_and_domain_invalid_bodies() {
        let (state, _) = state();
        for body in [
            br#"{"version":2,"reason":"Approved rollout","targetMonth":"2026-12"}"#.as_slice(),
            br#"{"version":2,"reason":"Approved rollout","targetMonth":"2026-12","minimumMarginBps":5000"#.as_slice(),
            br#"{"version":"2","reason":"Approved rollout","targetMonth":"2026-12","minimumMarginBps":5000}"#.as_slice(),
        ] {
            assert_error(
                block_on(state.approve(&headers(Some(ORIGIN), Some(KEY)), "acme", None, body)),
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            );
        }
        let oversized = vec![b'x'; BODY_LIMIT + 1];
        assert_error(
            block_on(state.approve(
                &headers(Some(ORIGIN), Some(KEY)),
                "acme",
                None,
                &oversized,
            )),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        for body in [
            br#"{"version":2,"reason":"Approved rollout after two shadow cycles","targetMonth":"2026-13","minimumMarginBps":5000}"#.as_slice(),
            br#"{"version":2,"reason":"Approved rollout after two shadow cycles","targetMonth":"2026-12","minimumMarginBps":10001}"#.as_slice(),
            br#"{"version":-1,"reason":"Approved rollout after two shadow cycles","targetMonth":"2026-12","minimumMarginBps":5000}"#.as_slice(),
            br#"{"version":2,"reason":"no","targetMonth":"2026-12","minimumMarginBps":5000}"#.as_slice(),
        ] {
            assert_error(
                block_on(state.approve(&headers(Some(ORIGIN), Some(KEY)), "acme", None, body)),
                StatusCode::UNPROCESSABLE_ENTITY,
                ROLLOUT_REVIEW_REQUIRED,
            );
        }
    }

    #[test]
    fn backend_errors_pass_through_and_bad_receipts_become_source_invalid() {
        let conflict = Arc::new(Fake {
            error: Some(BusinessError::new(
                FailureKind::Conflict,
                "ROLLOUT_ALREADY_APPROVED",
                "This rollout decision is already recorded.",
            )),
            ..Fake::ok()
        });
        assert_error(
            block_on(state_with(conflict).approve(
                &headers(Some(ORIGIN), Some(KEY)),
                "acme",
                None,
                BODY,
            )),
            StatusCode::CONFLICT,
            (
                "ROLLOUT_ALREADY_APPROVED",
                "This rollout decision is already recorded.",
            ),
        );
        for data in [json!({"ok": false}), json!({"ok": true, "extra": 1}), json!(null)] {
            let fake = Arc::new(Fake {
                data,
                ..Fake::ok()
            });
            assert_error(
                block_on(state_with(fake).approve(
                    &headers(Some(ORIGIN), Some(KEY)),
                    "acme",
                    None,
                    BODY,
                )),
                StatusCode::SERVICE_UNAVAILABLE,
                SOURCE_INVALID,
            );
        }
    }

    #[test]
    fn configuration_requires_exact_distinct_registered_targets() {
        let fake = Arc::new(Fake::ok());
        let duplicate = BillingTargetRolloutHttpState::new(vec![
            target(fake.clone()),
            target(fake.clone()),
        ])
        .err().expect("duplicate target must be rejected");
        assert_eq!(
            (duplicate.kind, duplicate.code, duplicate.message),
            (
                FailureKind::InvalidInput,
                CONFIGURATION_INVALID.0,
                CONFIGURATION_INVALID.1
            )
        );
        for mutate in [
            (|t: &mut BillingTargetRolloutHttpTarget| t.origin = "https://x.test/path".into())
                as fn(&mut BillingTargetRolloutHttpTarget),
            (|t: &mut BillingTargetRolloutHttpTarget| t.holding_slug = "ACME".into()),
            (|t: &mut BillingTargetRolloutHttpTarget| t.host = String::new()),
        ] {
            let mut bad = target(fake.clone());
            mutate(&mut bad);
            let error = BillingTargetRolloutHttpState::new(vec![bad]).err().expect("duplicate target must be rejected");
            assert_eq!(
                (error.kind, error.code, error.message),
                (
                    FailureKind::InvalidInput,
                    CONFIGURATION_INVALID.0,
                    CONFIGURATION_INVALID.1
                )
            );
        }
        assert!(billing_target_rollout_router(vec![target(fake.clone())]).is_ok());
        assert!(
            billing_target_rollout_router(vec![target(fake.clone()), target(fake)]).is_err()
        );
    }
}
