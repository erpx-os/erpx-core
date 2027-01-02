//! Owner-local HTTP ingress for native Billing target evidence commands.
//!
//! Covers `record-operating-cost`, `review-target-capacity` and
//! `approve-target-extra`. Transport facts only; the Account/Platform session,
//! current Holding authority, trusted Beta storage limit and serializable
//! Control unit remain composition responsibilities supplied through the
//! backend trait. Rollout approval retains its dedicated route.
use crate::domain::target_evidence_command::{
    ApproveTargetExtra, BillingTargetEvidenceCommand, RecordOperatingCost, ReviewTargetCapacity,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type BillingTargetEvidenceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BillingTargetEvidenceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: BillingTargetEvidenceCommand,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingTargetEvidenceHttpResponse {
    /// Exact `{ok:true}` command receipt.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

/// Composition owns the session, authority, trusted storage cap and unit.
pub trait BillingTargetEvidenceHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: BillingTargetEvidenceHttpRequest<'a>,
    ) -> BillingTargetEvidenceHttpFuture<'a, BillingTargetEvidenceHttpResponse>;
}

pub struct BillingTargetEvidenceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BillingTargetEvidenceHttpBackend>,
}

pub struct BillingTargetEvidenceHttpState {
    targets: BTreeMap<(String, String, String), BillingTargetEvidenceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingTargetEvidenceHttpTarget,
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
    BusinessError::invalid("VALIDATION_FAILED", "Use a valid target evidence request.")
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
        "BILLING_TARGET_EVIDENCE_SOURCE_INVALID",
        "The native target evidence response is unavailable.",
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
struct OperatingCostBody {
    version: i64,
    reason: String,
    target_month: String,
    category: String,
    amount_satang: i64,
    evidence_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CapacityBody {
    version: i64,
    reason: String,
    target_month: String,
    projected_original_bytes: i64,
    primary_available_bytes: i64,
    backup_available_bytes: i64,
    reserved_bytes: i64,
    company_limit_bytes: i64,
    evidence_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ExtraBody {
    version: i64,
    reason: String,
    target_month: String,
    extra_kind: String,
    amount_satang: i64,
    service_start: i64,
    service_end: i64,
    note: String,
    evidence_id: String,
}

impl BillingTargetEvidenceHttpState {
    pub fn new(targets: Vec<BillingTargetEvidenceHttpTarget>) -> Result<Self, BusinessError> {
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
                    "BILLING_TARGET_EVIDENCE_HTTP_CONFIGURATION_INVALID",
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

    async fn execute(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
        build: impl FnOnce(&[u8], CommandKey) -> Result<BillingTargetEvidenceCommand, BusinessError>,
    ) -> Response {
        let result: Result<Response, BusinessError> = async {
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
            let command = build(body, CommandKey::new(key)?)?;
            command.validate()?;
            let response = target
                .target
                .backend
                .execute(BillingTargetEvidenceHttpRequest {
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
        .await;
        result.unwrap_or_else(error_response)
    }
}

fn operating_cost(
    body: &[u8],
    key: CommandKey,
) -> Result<BillingTargetEvidenceCommand, BusinessError> {
    let parsed =
        serde_json::from_slice::<OperatingCostBody>(body).map_err(|_| request_invalid())?;
    Ok(BillingTargetEvidenceCommand::OperatingCost(
        RecordOperatingCost {
            key,
            expected_version: parsed.version,
            reason: parsed.reason,
            target_month: parsed.target_month,
            category: parsed.category,
            amount_satang: parsed.amount_satang,
            evidence_id: RecordId::new(parsed.evidence_id)?,
        },
    ))
}

fn capacity(body: &[u8], key: CommandKey) -> Result<BillingTargetEvidenceCommand, BusinessError> {
    let parsed = serde_json::from_slice::<CapacityBody>(body).map_err(|_| request_invalid())?;
    Ok(BillingTargetEvidenceCommand::Capacity(
        ReviewTargetCapacity {
            key,
            expected_version: parsed.version,
            reason: parsed.reason,
            target_month: parsed.target_month,
            projected_original_bytes: parsed.projected_original_bytes,
            primary_available_bytes: parsed.primary_available_bytes,
            backup_available_bytes: parsed.backup_available_bytes,
            reserved_bytes: parsed.reserved_bytes,
            company_limit_bytes: parsed.company_limit_bytes,
            evidence_id: RecordId::new(parsed.evidence_id)?,
        },
    ))
}

fn extra(body: &[u8], key: CommandKey) -> Result<BillingTargetEvidenceCommand, BusinessError> {
    let parsed = serde_json::from_slice::<ExtraBody>(body).map_err(|_| request_invalid())?;
    Ok(BillingTargetEvidenceCommand::Extra(ApproveTargetExtra {
        key,
        expected_version: parsed.version,
        reason: parsed.reason,
        target_month: parsed.target_month,
        extra_kind: parsed.extra_kind,
        amount_satang: parsed.amount_satang,
        service_start: parsed.service_start,
        service_end: parsed.service_end,
        note: parsed.note,
        evidence_id: RecordId::new(parsed.evidence_id)?,
    }))
}

async fn operating_handler(
    State(state): State<Arc<BillingTargetEvidenceHttpState>>,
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
        .execute(
            &headers,
            &holding_slug,
            query.as_deref(),
            &body,
            operating_cost,
        )
        .await
}

async fn capacity_handler(
    State(state): State<Arc<BillingTargetEvidenceHttpState>>,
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
        .execute(&headers, &holding_slug, query.as_deref(), &body, capacity)
        .await
}

async fn extra_handler(
    State(state): State<Arc<BillingTargetEvidenceHttpState>>,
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
        .execute(&headers, &holding_slug, query.as_deref(), &body, extra)
        .await
}

pub fn billing_target_evidence_router(
    targets: Vec<BillingTargetEvidenceHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingTargetEvidenceHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/target/evidence/operating-cost",
            post(operating_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/target/evidence/capacity",
            post(capacity_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/target/extra",
            post(extra_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        error: Mutex<Option<BusinessError>>,
        data: Mutex<Value>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                error: Mutex::new(None),
                data: Mutex::new(json!({"ok": true})),
            }
        }
    }

    impl BillingTargetEvidenceHttpBackend for Fake {
        fn execute<'a>(
            &'a self,
            request: BillingTargetEvidenceHttpRequest<'a>,
        ) -> BillingTargetEvidenceHttpFuture<'a, BillingTargetEvidenceHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}:{}:{}",
                    request.host,
                    request.holding_slug,
                    request.command.action(),
                    request.command.expected_version()
                ));
                if let Some(error) = self.error.lock().unwrap().take() {
                    return Err(error);
                }
                Ok(BillingTargetEvidenceHttpResponse {
                    data: self.data.lock().unwrap().clone(),
                    context: json!({"companyId": "acme-co"}),
                })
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
        fn company_target(company_id: &str) -> BillingTargetEvidenceHttpTarget {
            BillingTargetEvidenceHttpTarget {
                host: "holding.erpxbrowser.test:3102".into(),
                holding_slug: "acme".into(),
                company_id: company_id.into(),
                origin: "http://127.0.0.1:3102".into(),
                backend: Arc::new(Fake::new()),
            }
        }
        let state = BillingTargetEvidenceHttpState::new(vec![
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

    fn state() -> (BillingTargetEvidenceHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake::new());
        let state = BillingTargetEvidenceHttpState::new(vec![BillingTargetEvidenceHttpTarget {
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

    const COST: &[u8] = br#"{"version":2,"reason":"Reviewed actual cost","targetMonth":"2026-09","category":"infrastructure","amountSatang":25000,"evidenceId":"evidence-1"}"#;
    const CAPACITY: &[u8] = br#"{"version":2,"reason":"Reviewed capacity","targetMonth":"2026-12","projectedOriginalBytes":10000000000,"primaryAvailableBytes":30000000000,"backupAvailableBytes":30000000000,"reservedBytes":1000000000,"companyLimitBytes":25000000000,"evidenceId":"evidence-1"}"#;
    const EXTRA: &[u8] = br#"{"version":2,"reason":"Reviewed extra service","targetMonth":"2026-12","extraKind":"setup","amountSatang":10000,"serviceStart":1796112000000,"serviceEnd":1796198400000,"note":"Setup","evidenceId":"evidence-1"}"#;

    #[test]
    fn forwards_exact_evidence_commands() {
        let (state, fake) = state();
        type Build = fn(&[u8], CommandKey) -> Result<BillingTargetEvidenceCommand, BusinessError>;
        for (build, body) in [
            (operating_cost as Build, COST),
            (capacity as Build, CAPACITY),
            (extra as Build, EXTRA),
        ] {
            let response = block_on(state.execute(
                &headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1")),
                "acme",
                None,
                body,
                build,
            ));
            assert_eq!(response.status(), StatusCode::OK);
        }
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "holding.erpxbrowser.test:3102:acme:record-operating-cost:2",
                "holding.erpxbrowser.test:3102:acme:review-target-capacity:2",
                "holding.erpxbrowser.test:3102:acme:approve-target-extra:2"
            ]
        );
    }

    #[test]
    fn rejects_wrong_origin_holding_key_and_body() {
        let (state, _) = state();
        for (origin, slug, key, body) in [
            (Some("https://evil.test"), "acme", Some("billing:evidence:1"), COST),
            (Some("http://127.0.0.1:3102"), "other", Some("billing:evidence:1"), COST),
            (Some("http://127.0.0.1:3102"), "acme", None, COST),
            (
                Some("http://127.0.0.1:3102"),
                "acme",
                Some("billing:evidence:1"),
                br#"{"version":2,"reason":"Reviewed actual cost","targetMonth":"2026-09","category":"infrastructure","amountSatang":25000,"evidenceId":"evidence-1","extra":true}"#,
            ),
        ] {
            let response = block_on(state.execute(&headers(origin, key), slug, None, body, operating_cost));
            assert!(response.status().is_client_error(), "{origin:?} {slug} {key:?}");
        }
    }

    const REQUEST_INVALID: (&str, &str) =
        ("VALIDATION_FAILED", "Use a valid target evidence request.");
    const DOMAIN_INVALID: (&str, &str) = (
        "BILLING_REQUEST_INVALID",
        "Use one bounded Billing request.",
    );
    const KEY_REQUIRED: (&str, &str) = (
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    );
    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN_FORBIDDEN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");
    const SOURCE_INVALID: (&str, &str) = (
        "BILLING_TARGET_EVIDENCE_SOURCE_INVALID",
        "The native target evidence response is unavailable.",
    );

    fn exact_error(code: &str, message: &str) -> String {
        format!("{{\"error\":{{\"code\":\"{code}\",\"message\":\"{message}\"}}}}")
    }

    async fn body_text(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    fn state_with(fake: Arc<Fake>) -> BillingTargetEvidenceHttpState {
        BillingTargetEvidenceHttpState::new(vec![BillingTargetEvidenceHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake,
        }])
        .unwrap()
    }

    // Wire passthrough the retained TS client depends on: backend conflicts
    // and unavailable errors keep their exact status/code/message, a receipt
    // other than {ok:true} fails closed as unavailable, and a request with
    // no Host cannot select a registered target.
    #[test]
    fn backend_errors_and_bad_receipt_keep_exact_envelopes() {
        let fake = Arc::new(Fake::new());
        *fake.error.lock().unwrap() =
            Some(crate::domain::target_evidence_command::month_not_closed());
        let state = state_with(fake);
        let response = block_on(state.execute(
            &headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1")),
            "acme",
            None,
            COST,
            operating_cost,
        ));
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(
            response.headers().get("content-type").unwrap(),
            "application/json"
        );
        assert_eq!(
            block_on(body_text(response)),
            exact_error(
                "MONTH_NOT_CLOSED",
                "Record actual operating costs only after the month ends."
            )
        );

        let fake = Arc::new(Fake::new());
        *fake.error.lock().unwrap() = Some(BusinessError::new(
            FailureKind::Unavailable,
            "BILLING_TARGET_EVIDENCE_BACKEND_UNAVAILABLE",
            "The native target evidence backend is unavailable.",
        ));
        let state = state_with(fake);
        let response = block_on(state.execute(
            &headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1")),
            "acme",
            None,
            CAPACITY,
            capacity,
        ));
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            block_on(body_text(response)),
            exact_error(
                "BILLING_TARGET_EVIDENCE_BACKEND_UNAVAILABLE",
                "The native target evidence backend is unavailable."
            )
        );

        let fake = Arc::new(Fake::new());
        *fake.data.lock().unwrap() = json!({"ok": false});
        let state = state_with(fake);
        let response = block_on(state.execute(
            &headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1")),
            "acme",
            None,
            EXTRA,
            extra,
        ));
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            block_on(body_text(response)),
            exact_error(SOURCE_INVALID.0, SOURCE_INVALID.1)
        );

        let state = state_with(Arc::new(Fake::new()));
        let response =
            block_on(state.execute(&HeaderMap::new(), "acme", None, COST, operating_cost));
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            block_on(body_text(response)),
            exact_error(NOT_FOUND.0, NOT_FOUND.1)
        );
    }

    const ROUTER_HOST: &str = "acme.example.test";
    const ROUTER_ORIGIN: &str = "https://acme.example.test";
    const COST_ROUTE: &str = "/api/v1/holdings/acme/billing/target/evidence/operating-cost";
    const CAPACITY_ROUTE: &str = "/api/v1/holdings/acme/billing/target/evidence/capacity";
    const EXTRA_ROUTE: &str = "/api/v1/holdings/acme/billing/target/extra";
    const EVIDENCE_OK: &str = "{\"context\":{\"companyId\":\"acme-co\"},\"data\":{\"ok\":true}}";
    const KEY: &str = "billing:evidence:1";

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let router = billing_target_evidence_router(vec![BillingTargetEvidenceHttpTarget {
            host: ROUTER_HOST.into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: ROUTER_ORIGIN.into(),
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

    fn raw_get(path: &str, host: &str, origin: Option<&str>) -> String {
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{origin}Connection: close\r\n\r\n")
    }

    fn raw_post(
        path: &str,
        host: &str,
        origin: Option<&str>,
        content_type: Option<&str>,
        key: Option<&str>,
        body: &str,
    ) -> String {
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        let content_type =
            content_type.map_or_else(String::new, |value| format!("Content-Type: {value}\r\n"));
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\n{origin}{content_type}{key}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    // TS-shaped wire: the retained client POSTs Host + Origin https://{host}
    // + Content-Type application/json + Idempotency-Key with the exact
    // camelCase bodies its builders emit for record-operating-cost,
    // review-target-capacity and approve-target-extra, and reads
    // {data:{ok:true}, context} from the 200 reply.
    #[tokio::test]
    async fn router_serves_ts_shaped_evidence_commands_and_rejects_edges_exact() {
        let fake = Arc::new(Fake::new());
        let addr = serve_router(fake.clone()).await;
        let json = Some("application/json");
        let origin = Some(ROUTER_ORIGIN);
        let key = Some(KEY);
        let cost = std::str::from_utf8(COST).unwrap();
        let capacity = std::str::from_utf8(CAPACITY).unwrap();
        let extra = std::str::from_utf8(EXTRA).unwrap();

        let (status, head, text) = http_raw(
            addr,
            raw_post(COST_ROUTE, ROUTER_HOST, origin, json, key, cost),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(text, EVIDENCE_OK);
        let head = head.to_ascii_lowercase();
        assert!(head.contains("content-type: application/json"), "{head}");
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");

        for (path, body) in [(CAPACITY_ROUTE, capacity), (EXTRA_ROUTE, extra)] {
            let (status, _, text) =
                http_raw(addr, raw_post(path, ROUTER_HOST, origin, json, key, body)).await;
            assert_eq!(status, 200, "{path}");
            assert_eq!(text, EVIDENCE_OK, "{path}");
        }

        let (status, _, text) = http_raw(
            addr,
            raw_post(COST_ROUTE, ROUTER_HOST, None, json, key, cost),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));

        // A charset parameter keeps the media type application/json.
        let (status, _, text) = http_raw(
            addr,
            raw_post(
                COST_ROUTE,
                ROUTER_HOST,
                origin,
                Some("application/json; charset=utf-8"),
                key,
                cost,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(text, EVIDENCE_OK);

        let (status, head, text) = http_raw(
            addr,
            raw_post(
                COST_ROUTE,
                ROUTER_HOST,
                Some("https://evil.example"),
                json,
                key,
                cost,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(text, exact_error(ORIGIN_FORBIDDEN.0, ORIGIN_FORBIDDEN.1));
        assert!(
            head.to_ascii_lowercase()
                .contains("cache-control: private, no-store")
        );

        let (status, _, text) = http_raw(
            addr,
            raw_post(COST_ROUTE, "evil.example.test", None, json, key, cost),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, exact_error(NOT_FOUND.0, NOT_FOUND.1));

        let (status, _, text) = http_raw(
            addr,
            raw_post(
                "/api/v1/holdings/other/billing/target/evidence/operating-cost",
                ROUTER_HOST,
                origin,
                json,
                key,
                cost,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(text, exact_error(NOT_FOUND.0, NOT_FOUND.1));

        for missing_key in [None, Some("abc"), Some("bad key!")] {
            let (status, _, text) = http_raw(
                addr,
                raw_post(COST_ROUTE, ROUTER_HOST, origin, json, missing_key, cost),
            )
            .await;
            assert_eq!(status, 422, "{missing_key:?}");
            assert_eq!(
                text,
                exact_error(KEY_REQUIRED.0, KEY_REQUIRED.1),
                "{missing_key:?}"
            );
        }
        let bad_category = cost.replace("infrastructure", "other");
        let unknown_field = format!("{{\"extra\":true,{}}}", &cost[1..cost.len() - 1]);
        let missing_field = cost.replace(",\"evidenceId\":\"evidence-1\"", "");
        for (path, ct, body) in [
            (format!("{COST_ROUTE}?version=2"), json, cost),
            (COST_ROUTE.to_owned(), Some("text/plain"), cost),
            (COST_ROUTE.to_owned(), None, cost),
            (COST_ROUTE.to_owned(), json, "not-json"),
            (COST_ROUTE.to_owned(), json, unknown_field.as_str()),
            (COST_ROUTE.to_owned(), json, missing_field.as_str()),
            (CAPACITY_ROUTE.to_owned(), json, cost),
        ] {
            let (status, _, text) =
                http_raw(addr, raw_post(&path, ROUTER_HOST, origin, ct, key, body)).await;
            assert_eq!(status, 422, "{path} {body}");
            assert_eq!(
                text,
                exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
                "{path} {body}"
            );
        }

        // Syntactically exact bodies that fail domain validation keep the
        // domain error envelopes the TS client passes through verbatim.
        let (status, _, text) = http_raw(
            addr,
            raw_post(COST_ROUTE, ROUTER_HOST, origin, json, key, &bad_category),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(DOMAIN_INVALID.0, DOMAIN_INVALID.1));

        let bad_extra = extra.replace("\"setup\"", "\"rent\"");
        let (status, _, text) = http_raw(
            addr,
            raw_post(EXTRA_ROUTE, ROUTER_HOST, origin, json, key, &bad_extra),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            text,
            exact_error(
                "EXTRA_APPROVAL_REQUIRED",
                "Service kind, amount, dates, description and approved quote evidence are required."
            )
        );

        let duplicate_origin = format!(
            "POST {COST_ROUTE} HTTP/1.1\r\nHost: {ROUTER_HOST}\r\nContent-Type: application/json\r\nIdempotency-Key: {KEY}\r\nOrigin: {ROUTER_ORIGIN}\r\nOrigin: {ROUTER_ORIGIN}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cost}",
            cost.len()
        );
        let (status, _, text) = http_raw(addr, duplicate_origin).await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        let duplicate_key = format!(
            "POST {COST_ROUTE} HTTP/1.1\r\nHost: {ROUTER_HOST}\r\nContent-Type: application/json\r\nIdempotency-Key: {KEY}\r\nIdempotency-Key: {KEY}\r\nOrigin: {ROUTER_ORIGIN}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{cost}",
            cost.len()
        );
        let (status, _, text) = http_raw(addr, duplicate_key).await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        let oversized = "x".repeat(BODY_LIMIT + 1);
        let (status, _, text) = http_raw(
            addr,
            raw_post(COST_ROUTE, ROUTER_HOST, origin, json, key, &oversized),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(text, exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1));

        let (status, _, text) = http_raw(addr, raw_get(COST_ROUTE, ROUTER_HOST, origin)).await;
        assert_eq!(status, 405);
        assert_eq!(text, "");

        for path in [
            "/api/v1/holdings/acme/billing/target/evidence",
            "/api/v1/holdings/acme/billing/target/rollout/approve",
            "/api/v1/holdings/acme/billing/target/evidence/operating-cost/",
        ] {
            let (status, _, text) =
                http_raw(addr, raw_post(path, ROUTER_HOST, origin, json, key, cost)).await;
            assert_eq!(status, 404, "{path}");
            assert_eq!(text, "", "{path}");
        }

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "acme.example.test:acme:record-operating-cost:2",
                "acme.example.test:acme:review-target-capacity:2",
                "acme.example.test:acme:approve-target-extra:2",
                "acme.example.test:acme:record-operating-cost:2",
            ]
        );
    }
}
