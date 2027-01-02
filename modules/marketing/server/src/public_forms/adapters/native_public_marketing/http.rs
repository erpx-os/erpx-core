//! Owner-local axum ingress for the anonymous public Marketing form.
//!
//! Transport facts only: a registered Host/Holding/origin target, the
//! bounded slug/form id, the exact Origin, the idempotency key, the
//! Cloudflare edge IP and one bounded JSON body. No session, cookie or
//! work-context header is read. Route:
//! `GET|POST /api/public/marketing/{holding_slug}/{form_id}` answering
//! `200 {data}` (GET presentation) and `201 {data:{id,status}}`
//! (POST submission), both with `Cache-Control: no-store`, mirroring
//! the retained Forms route (`products/forms/ui/.../route.ts`).

use crate::public_forms::adapters::native_public_form::domain::valid_id;
use crate::public_forms::adapters::native_public_presentation::http::{
    Backend as PresentationBackend, UnmountedBackend as UnmountedPresentationBackend,
};
use crate::public_forms::adapters::native_public_submission::Receipt;
use crate::public_forms::adapters::native_public_submission::domain::{BODY_LIMIT, parse_wire};
use crate::public_forms::adapters::native_public_submission::http::{
    Backend as SubmissionBackend, SubmissionRequest, UnmountedBackend as UnmountedSubmissionBackend,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// One registered Holding target for the public route. `versioned` is
/// the host-derived submission pin: the retained route submits
/// versioned only on the Forms product host
/// (`productHostForHost(host) === 'forms'`), so composition sets it
/// per registered Host.
pub struct Target {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub versioned: bool,
    pub presentation: Arc<dyn PresentationBackend>,
    pub submission: Arc<dyn SubmissionBackend>,
}

struct StateInner {
    targets: BTreeMap<(String, String), Target>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_PUBLIC_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn invalid_form() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_PUBLIC_FORM_INVALID",
        "Use a bounded public form id.",
    )
}
fn invalid_submission() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_PUBLIC_SUBMISSION_INVALID",
        "Use one bounded public form submission.",
    )
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the form website.",
    )
}
fn content_type_unsupported() -> BusinessError {
    BusinessError::invalid("CONTENT_TYPE_UNSUPPORTED", "Use form submission JSON.")
}
fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}
fn body_too_large() -> BusinessError {
    BusinessError::invalid("BODY_TOO_LARGE", "Form submission is too large.")
}
fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Invalid form submission.")
}
fn invalid_encoding() -> BusinessError {
    BusinessError::invalid(
        "INVALID_ENCODING",
        "Form submission must contain valid UTF-8.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

fn status(error: &BusinessError) -> StatusCode {
    match error.code {
        "FORM_RATE_LIMIT" => return StatusCode::TOO_MANY_REQUESTS,
        "BODY_TOO_LARGE" => return StatusCode::PAYLOAD_TOO_LARGE,
        "CONTENT_TYPE_UNSUPPORTED" => return StatusCode::UNSUPPORTED_MEDIA_TYPE,
        _ => {}
    }
    match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(&error),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn data_response(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(serde_json::json!({"data": value}))).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn receipt_response(receipt: Receipt) -> Response {
    let mut response = (
        StatusCode::CREATED,
        Json(serde_json::json!({"data":{"id":receipt.id,"status":receipt.status}})),
    )
        .into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Single-valued header read: a duplicated or non-UTF-8 header behaves
/// as absent, which fails the caller's exact check closed.
fn header_value(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first.to_str().ok().map(|value| value.to_owned())
}

fn now_ms() -> Result<i64, BusinessError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .map_err(|_| invalid_submission())
}

fn target_for<'a>(
    state: &'a StateInner,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(&'a Target, String), BusinessError> {
    let host = header_value(headers, header::HOST)
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host.clone(), slug.to_owned()))
        .ok_or_else(missing)?;
    Ok((target, host))
}

async fn get_inner(
    state: &StateInner,
    slug: &str,
    form_id: &str,
    request: Request,
) -> Result<serde_json::Value, BusinessError> {
    if !valid_slug(slug) || !valid_id(form_id) {
        return Err(invalid_form());
    }
    let headers = request.headers().clone();
    let (target, _host) = target_for(state, &headers, slug)?;
    target.presentation.presentation(form_id).await
}

async fn get_form(
    State(state): State<Arc<StateInner>>,
    Path((slug, form_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    match get_inner(&state, &slug, &form_id, request).await {
        Ok(value) => data_response(value),
        Err(error) => error_response(error),
    }
}

fn raw_field_gate(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), BusinessError> {
    for (field, min, max) in [
        ("contactName", 2usize, 160usize),
        ("contactDetail", 3, 2000),
        ("brief", 3, 3000),
        ("source", 2, 120),
    ] {
        if let Some(value) = object
            .get(field)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
        {
            let count = value.chars().count();
            if count < min || count > max || value.chars().any(|ch| ch.is_control()) {
                return Err(invalid_submission());
            }
        }
    }
    if let Some(value) = object.get("campaignId").and_then(serde_json::Value::as_str)
        && (value.chars().count() > 200 || value.chars().any(|ch| ch.is_control()))
    {
        return Err(invalid_submission());
    }
    if let Some(value) = object.get("formVersion") {
        let version = value
            .as_i64()
            .filter(|version| (1..=9_007_199_254_740_991).contains(version))
            .ok_or_else(invalid_submission)?;
        let _ = version;
    }
    Ok(())
}

async fn post_inner(
    state: &StateInner,
    slug: &str,
    form_id: &str,
    request: Request,
) -> Result<Receipt, BusinessError> {
    if !valid_slug(slug) || !valid_id(form_id) || request.uri().query().is_some() {
        return Err(invalid_submission());
    }
    let headers = request.headers().clone();
    let (target, host) = target_for(state, &headers, slug)?;
    if header_value(&headers, header::ORIGIN).as_deref() != Some(target.origin.as_str()) {
        return Err(origin_forbidden());
    }
    let json_content = header_value(&headers, header::CONTENT_TYPE).is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    });
    if !json_content {
        return Err(content_type_unsupported());
    }
    let key = header_value(&headers, HeaderName::from_static("idempotency-key"))
        .filter(|value| {
            (8..=180).contains(&value.chars().count())
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
        })
        .ok_or_else(command_key_required)?;
    // Only the Cloudflare edge address may key the rate limit; absent
    // (local dev) keeps the historical `local` key. A duplicated
    // header reads as a joined chain and fails closed, like the
    // retained route's forwarded-chain rejection.
    let cf_name = HeaderName::from_static("cf-connecting-ip");
    let ip_values: Vec<&str> = headers
        .get_all(&cf_name)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .collect();
    let ip = if ip_values.is_empty() && headers.get_all(&cf_name).iter().count() == 0 {
        "local".to_owned()
    } else if ip_values.len() == 1 {
        let ip = ip_values[0].trim().to_owned();
        if ip.is_empty()
            || ip.chars().count() > 200
            || ip
                .chars()
                .any(|ch| ch.is_whitespace() || ch == ',' || ch.is_control())
        {
            return Err(invalid_submission());
        }
        ip
    } else {
        return Err(invalid_submission());
    };
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| body_too_large())?;
    let text = std::str::from_utf8(&bytes).map_err(|_| invalid_encoding())?;
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| invalid_json())?;
    let mut object = value.as_object().cloned().ok_or_else(invalid_submission)?;
    const ALLOWED: [&str; 7] = [
        "contactName",
        "contactDetail",
        "brief",
        "consentAccepted",
        "source",
        "campaignId",
        "formVersion",
    ];
    if object.keys().any(|name| !ALLOWED.contains(&name.as_str())) {
        return Err(invalid_submission());
    }
    if object.get("campaignId") == Some(&serde_json::Value::Null) {
        object.remove("campaignId");
    }
    if object.get("formVersion") == Some(&serde_json::Value::Null) {
        object.remove("formVersion");
    }
    raw_field_gate(&object)?;
    object.insert(
        "versioned".into(),
        serde_json::Value::Bool(target.versioned),
    );
    let wire = parse_wire(&serde_json::Value::Object(object))?;
    target
        .submission
        .submit(SubmissionRequest {
            host: &host,
            holding_slug: slug,
            form_id,
            key: &key,
            ip: &ip,
            versioned: wire.versioned,
            body: &wire.body,
            now_ms: now_ms()?,
        })
        .await
}

async fn post_form(
    State(state): State<Arc<StateInner>>,
    Path((slug, form_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    match post_inner(&state, &slug, &form_id, request).await {
        Ok(receipt) => receipt_response(receipt),
        Err(error) => error_response(error),
    }
}

fn state_from(targets: Vec<Target>) -> Result<Arc<StateInner>, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !target.origin.starts_with("https://")
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Arc::new(StateInner {
        targets: configured,
    }))
}

/// Router over one presentation+submission backend pair per target.
pub fn router(targets: Vec<Target>) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/public/marketing/{holding_slug}/{form_id}",
            get(get_form).post(post_form),
        )
        .with_state(state_from(targets)?))
}

/// Router whose backends all fail closed until composition binds the
/// real purchase-wrapped backends per Holding. Entries are
/// `(host, holding_slug, origin, versioned)`.
pub fn router_unmounted(
    targets: Vec<(String, String, String, bool)>,
) -> Result<Router, BusinessError> {
    router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin, versioned)| Target {
                host,
                holding_slug,
                origin,
                versioned,
                presentation: Arc::new(UnmountedPresentationBackend),
                submission: Arc::new(UnmountedSubmissionBackend),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public_forms::adapters::native_public_presentation::http::PresentationFuture;
    use crate::public_forms::adapters::native_public_submission::http::SubmissionFuture;
    use std::sync::Mutex;

    #[derive(Clone, Default)]
    struct FakePresentation {
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl PresentationBackend for FakePresentation {
        fn presentation<'a>(&'a self, form_id: &'a str) -> PresentationFuture<'a> {
            self.calls.lock().unwrap().push(form_id.to_owned());
            let form_id = form_id.to_owned();
            Box::pin(async move {
                Ok(serde_json::json!({
                    "id": form_id,
                    "name": "Inquiry",
                    "version": 2,
                    "preview": {},
                    "presentation": {"ready": true, "blockers": [], "content": null, "media": null},
                    "consentRequired": true
                }))
            })
        }
    }

    #[derive(Clone, Default)]
    struct FakeSubmission {
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl SubmissionBackend for FakeSubmission {
        fn submit<'a>(&'a self, request: SubmissionRequest<'a>) -> SubmissionFuture<'a> {
            self.calls.lock().unwrap().push(format!(
                "key={} ip={} versioned={} form={} name={} campaign={:?} formVersion={:?}",
                request.key,
                request.ip,
                request.versioned,
                request.form_id,
                request.body.contact_name,
                request.body.campaign_id,
                request.body.form_version,
            ));
            Box::pin(async {
                Ok(Receipt {
                    id: "cand-1".into(),
                    status: "pending",
                })
            })
        }
    }

    fn fake_state(presentation: FakePresentation, submission: FakeSubmission) -> Arc<StateInner> {
        state_from(vec![Target {
            host: "acme.example".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example".into(),
            versioned: true,
            presentation: Arc::new(presentation),
            submission: Arc::new(submission),
        }])
        .unwrap()
    }

    fn request(uri: &str, headers: &[(&str, &str)], body: &str) -> Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let mut builder = Request::builder()
            .header(header::HOST, "acme.example")
            .uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    fn post_request(uri: &str, body: &str, extra: &[(&str, &str)]) -> Request {
        let mut headers = vec![
            ("origin", "https://acme.example"),
            ("content-type", "application/json"),
            ("idempotency-key", "public-key-123456"),
        ];
        headers.extend_from_slice(extra);
        request(uri, &headers, body)
    }

    const VALID_BODY: &str = r#"{"contactName":"Test guest","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site","formVersion":2}"#;

    async fn response_full(response: Response) -> (StatusCode, HeaderMap, serde_json::Value) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
        (status, headers, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn router_rejects_empty_duplicate_and_bad_targets() {
        let target = || Target {
            host: "acme.example".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example".into(),
            versioned: true,
            presentation: Arc::new(FakePresentation::default()),
            submission: Arc::new(FakeSubmission::default()),
        };
        assert!(router(vec![target()]).is_ok());
        assert!(router(vec![]).is_err());
        assert!(router(vec![target(), target()]).is_err());
        let mut bad = target();
        bad.holding_slug = "Acme".into();
        assert!(router(vec![bad]).is_err());
        let mut bad_origin = target();
        bad_origin.origin = "http://acme.example".into();
        assert!(router(vec![bad_origin]).is_err());
        assert_eq!(
            router(vec![]).unwrap_err().code,
            "MARKETING_PUBLIC_CONFIG_INVALID"
        );
    }

    #[tokio::test]
    async fn get_serves_presentation_and_validates_ids_first() {
        let presentation = FakePresentation::default();
        let state = fake_state(presentation.clone(), FakeSubmission::default());
        let response = get_form(
            State(state.clone()),
            Path(("acme".into(), "form-1".into())),
            request("/api/public/marketing/acme/form-1", &[], ""),
        )
        .await;
        let (status, headers, value) = response_full(response).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(value["data"]["consentRequired"], true);
        assert_eq!(headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
        assert_eq!(*presentation.calls.lock().unwrap(), ["form-1"]);

        let response = get_form(
            State(state.clone()),
            Path(("Acme".into(), "form-1".into())),
            request("/api/public/marketing/Acme/form-1", &[], ""),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "MARKETING_PUBLIC_FORM_INVALID");
        assert_eq!(presentation.calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn post_happy_path_passes_key_ip_versioned_and_trimmed_body() {
        let submission = FakeSubmission::default();
        let state = fake_state(FakePresentation::default(), submission.clone());
        let response = post_form(
            State(state),
            Path(("acme".into(), "form-1".into())),
            post_request(
                "/api/public/marketing/acme/form-1",
                VALID_BODY,
                &[("cf-connecting-ip", "203.0.113.7")],
            ),
        )
        .await;
        let (status, headers, value) = response_full(response).await;
        assert_eq!(status, StatusCode::CREATED, "{value}");
        assert_eq!(
            value,
            serde_json::json!({"data": {"id": "cand-1", "status": "pending"}})
        );
        assert_eq!(headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
        assert_eq!(
            *submission.calls.lock().unwrap(),
            [
                "key=public-key-123456 ip=203.0.113.7 versioned=true form=form-1 name=Test guest campaign=None formVersion=Some(2)"
            ]
        );
    }

    #[tokio::test]
    async fn post_guards_fail_closed_before_backend() {
        let submission = FakeSubmission::default();
        let state = fake_state(FakePresentation::default(), submission.clone());

        // Query string is rejected before origin/body.
        let response = post_form(
            State(state.clone()),
            Path(("acme".into(), "form-1".into())),
            post_request("/api/public/marketing/acme/form-1?x=1", VALID_BODY, &[]),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value["error"]["code"],
            "MARKETING_PUBLIC_SUBMISSION_INVALID"
        );

        // Bad origin.
        let bad_origin = request(
            "/api/public/marketing/acme/form-1",
            &[
                ("origin", "https://evil.example"),
                ("content-type", "application/json"),
                ("idempotency-key", "public-key-123456"),
            ],
            VALID_BODY,
        );
        let response = post_form(
            State(state.clone()),
            Path(("acme".into(), "form-1".into())),
            bad_origin,
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");

        // Wrong content type wins over a missing key (retained order).
        let wrong_type = request(
            "/api/public/marketing/acme/form-1",
            &[
                ("origin", "https://acme.example"),
                ("content-type", "text/plain"),
            ],
            VALID_BODY,
        );
        let response = post_form(
            State(state.clone()),
            Path(("acme".into(), "form-1".into())),
            wrong_type,
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(value["error"]["code"], "CONTENT_TYPE_UNSUPPORTED");

        // Spoofable forwarding chain never reaches the backend.
        let response = post_form(
            State(state.clone()),
            Path(("acme".into(), "form-1".into())),
            post_request(
                "/api/public/marketing/acme/form-1",
                VALID_BODY,
                &[("cf-connecting-ip", "203.0.113.7, 198.51.100.2")],
            ),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value["error"]["code"],
            "MARKETING_PUBLIC_SUBMISSION_INVALID"
        );

        // Unknown member and malformed JSON.
        for (body, code) in [
            (
                r#"{"contactName":"Test guest","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site","extra":1}"#,
                "MARKETING_PUBLIC_SUBMISSION_INVALID",
            ),
            ("{x", "INVALID_JSON"),
        ] {
            let response = post_form(
                State(state.clone()),
                Path(("acme".into(), "form-1".into())),
                post_request("/api/public/marketing/acme/form-1", body, &[]),
            )
            .await;
            let (status, _, value) = response_full(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            assert_eq!(value["error"]["code"], code, "{body}");
        }
        assert!(submission.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn post_raw_gate_uses_trimmed_utf8_bounds_and_null_means_absent() {
        let submission = FakeSubmission::default();
        let state = fake_state(FakePresentation::default(), submission.clone());

        // Padded raw value over 160 bytes but trimmed within bound:
        // accepted and forwarded trimmed (zod trim parity).
        let padded = format!(
            r#"{{"contactName":"  {}","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site","formVersion":2}}"#,
            "a".repeat(159)
        );
        let response = post_form(
            State(state.clone()),
            Path(("acme".into(), "form-1".into())),
            post_request("/api/public/marketing/acme/form-1", &padded, &[]),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::CREATED, "{value}");
        assert_eq!(submission.calls.lock().unwrap().len(), 1);

        let multibyte_name = "é".repeat(160);
        let multibyte = format!(
            r#"{{"contactName":"{}","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site","formVersion":2}}"#,
            multibyte_name
        );
        let response = post_form(
            State(state.clone()),
            Path(("acme".into(), "form-1".into())),
            post_request("/api/public/marketing/acme/form-1", &multibyte, &[]),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::CREATED, "{value}");
        assert_eq!(submission.calls.lock().unwrap().len(), 2);
        assert!(
            submission.calls.lock().unwrap()[1].contains(&format!("name={multibyte_name}")),
            "{:?}",
            submission.calls.lock().unwrap()[1]
        );
        let over = format!(
            r#"{{"contactName":"{}","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site","formVersion":2}}"#,
            "😀".repeat(161)
        );
        let response = post_form(
            State(state.clone()),
            Path(("acme".into(), "form-1".into())),
            post_request("/api/public/marketing/acme/form-1", &over, &[]),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            value["error"]["code"],
            "MARKETING_PUBLIC_SUBMISSION_INVALID"
        );
        assert_eq!(submission.calls.lock().unwrap().len(), 2);

        // Explicit null campaignId/formVersion mean absent.
        let nulls = r#"{"contactName":"Test guest","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site","campaignId":null,"formVersion":null}"#;
        let response = post_form(
            State(state),
            Path(("acme".into(), "form-1".into())),
            post_request("/api/public/marketing/acme/form-1", nulls, &[]),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::CREATED, "{value}");
        let calls = submission.calls.lock().unwrap().clone();
        assert_eq!(calls.len(), 3);
        assert!(calls[2].contains("campaign=None"), "{calls:?}");
        assert!(calls[2].contains("formVersion=None"), "{calls:?}");
        assert!(calls[2].contains("ip=local"), "{calls:?}");
    }

    #[tokio::test]
    async fn post_abuse_gates_fail_closed_before_backend() {
        let submission = FakeSubmission::default();
        let state = fake_state(FakePresentation::default(), submission.clone());
        fn slug_form() -> Path<(String, String)> {
            Path(("acme".into(), "form-1".into()))
        }

        // Oversized body: the bounded read answers 413 before parsing.
        let big = "a".repeat(32 * 1024 + 1);
        let response = post_form(
            State(state.clone()),
            slug_form(),
            post_request("/api/public/marketing/acme/form-1", &big, &[]),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{value}");
        assert_eq!(value["error"]["code"], "BODY_TOO_LARGE");

        // Invalid UTF-8 and empty bodies keep their retained codes.
        for (body, code) in [
            ("\u{fffd}{x".to_owned(), "INVALID_JSON"),
            (String::new(), "INVALID_JSON"),
        ] {
            let response = post_form(
                State(state.clone()),
                slug_form(),
                post_request("/api/public/marketing/acme/form-1", &body, &[]),
            )
            .await;
            let (status, _, value) = response_full(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            assert_eq!(value["error"]["code"], code, "{body}");
        }
        let raw_builder = Request::builder()
            .header(header::HOST, "acme.example")
            .header("origin", "https://acme.example")
            .header("content-type", "application/json")
            .header("idempotency-key", "public-key-123456")
            .uri("/api/public/marketing/acme/form-1");
        let raw_request = raw_builder
            .body(erpx_platform_runtime_server::public::http_support::body::Body::from(
                vec![0xff_u8, 0xfe],
            ))
            .unwrap();
        let response = post_form(State(state.clone()), slug_form(), raw_request).await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "INVALID_ENCODING");

        // Missing and too-short idempotency keys.
        for headers in [
            vec![
                ("origin", "https://acme.example"),
                ("content-type", "application/json"),
            ],
            vec![
                ("origin", "https://acme.example"),
                ("content-type", "application/json"),
                ("idempotency-key", "short"),
            ],
        ] {
            let response = post_form(
                State(state.clone()),
                slug_form(),
                request("/api/public/marketing/acme/form-1", &headers, VALID_BODY),
            )
            .await;
            let (status, _, value) = response_full(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{value}");
            assert_eq!(value["error"]["code"], "COMMAND_KEY_REQUIRED");
        }

        // Duplicated edge-IP headers read as a spoofable chain.
        let response = post_form(
            State(state.clone()),
            slug_form(),
            post_request(
                "/api/public/marketing/acme/form-1",
                VALID_BODY,
                &[
                    ("cf-connecting-ip", "203.0.113.7"),
                    ("cf-connecting-ip", "198.51.100.2"),
                ],
            ),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "MARKETING_PUBLIC_SUBMISSION_INVALID");

        // Field abuse gates: consent, control characters, version pin,
        // campaign bound and the zod UTF-16 minima.
        let long_campaign = "c".repeat(201);
        for body in [
            r#"{"contactName":"Test guest","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":false,"source":"hotel site","formVersion":2}"#.to_owned(),
            "{\"contactName\":\"Test guest\",\"contactDetail\":\"guest@example.invalid\",\"brief\":\"Room\\tinquiry\",\"consentAccepted\":true,\"source\":\"hotel site\",\"formVersion\":2}".to_owned(),
            r#"{"contactName":"Test guest","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site","formVersion":0}"#.to_owned(),
            r#"{"contactName":"Test guest","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site","formVersion":2.5}"#.to_owned(),
            r#"{"contactName":"Test guest","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site","formVersion":9007199254740992}"#.to_owned(),
            format!(
                r#"{{"contactName":"Test guest","contactDetail":"guest@example.invalid","brief":"Room inquiry","consentAccepted":true,"source":"hotel site","campaignId":"{long_campaign}","formVersion":2}}"#
            ),
            "{\"contactName\":\"Test guest\",\"contactDetail\":\"éé\",\"brief\":\"Room inquiry\",\"consentAccepted\":true,\"source\":\"hotel site\",\"formVersion\":2}".to_owned(),
        ] {
            let response = post_form(
                State(state.clone()),
                slug_form(),
                post_request("/api/public/marketing/acme/form-1", &body, &[]),
            )
            .await;
            let (status, _, value) = response_full(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}: {value}");
            assert_eq!(
                value["error"]["code"], "MARKETING_PUBLIC_SUBMISSION_INVALID",
                "{body}"
            );
        }
        assert!(submission.calls.lock().unwrap().is_empty());

        // Unknown registered target answers the native 404 on both verbs.
        let unknown_post = {
            use erpx_platform_runtime_server::public::http_support::body::Body;
            Request::builder()
                .header(header::HOST, "unknown.example")
                .header("origin", "https://acme.example")
                .header("content-type", "application/json")
                .header("idempotency-key", "public-key-123456")
                .uri("/api/public/marketing/acme/form-1")
                .body(Body::from(VALID_BODY.to_owned()))
                .unwrap()
        };
        let response = post_form(State(state.clone()), slug_form(), unknown_post).await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");

        // GET keeps the retained route's query-ignoring behaviour.
        let response = get_form(
            State(state),
            slug_form(),
            request("/api/public/marketing/acme/form-1?x=1", &[], ""),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::OK, "{value}");
    }

    #[tokio::test]
    async fn unmounted_backends_fail_closed() {
        let state = state_from(vec![Target {
            host: "acme.example".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example".into(),
            versioned: false,
            presentation: Arc::new(UnmountedPresentationBackend),
            submission: Arc::new(UnmountedSubmissionBackend),
        }])
        .unwrap();
        let response = post_form(
            State(state.clone()),
            Path(("acme".into(), "form-1".into())),
            post_request("/api/public/marketing/acme/form-1", VALID_BODY, &[]),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            value["error"]["code"],
            "MARKETING_PUBLIC_SUBMISSION_UNAVAILABLE"
        );

        let response = get_form(
            State(state),
            Path(("acme".into(), "form-1".into())),
            request("/api/public/marketing/acme/form-1", &[], ""),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(value["error"]["code"], "MARKETING_PUBLIC_FORM_UNAVAILABLE");
    }

    #[tokio::test]
    async fn post_origin_and_encoding_guards_reject_before_unmounted_backend() {
        let state = state_from(vec![Target {
            host: "acme.example".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example".into(),
            versioned: false,
            presentation: Arc::new(UnmountedPresentationBackend),
            submission: Arc::new(UnmountedSubmissionBackend),
        }])
        .unwrap();
        fn raw(origin: Option<&str>, body: Vec<u8>) -> Request {
            use erpx_platform_runtime_server::public::http_support::body::Body;
            let mut builder = Request::builder()
                .header(header::HOST, "acme.example")
                .header("content-type", "application/json")
                .header("idempotency-key", "public-key-123456")
                .uri("/api/public/marketing/acme/form-1");
            if let Some(origin) = origin {
                builder = builder.header("origin", origin);
            }
            builder.body(Body::from(body)).unwrap()
        }
        let bad_utf8 = vec![0xff_u8, 0xfe];
        for (origin, body, code) in [
            (None, VALID_BODY.as_bytes().to_vec(), "ORIGIN_FORBIDDEN"),
            (
                Some("https://evil.example"),
                bad_utf8.clone(),
                "ORIGIN_FORBIDDEN",
            ),
            (Some("https://acme.example"), bad_utf8, "INVALID_ENCODING"),
        ] {
            let response = post_form(
                State(state.clone()),
                Path(("acme".into(), "form-1".into())),
                raw(origin, body),
            )
            .await;
            let (status, _, value) = response_full(response).await;
            assert_eq!(value["error"]["code"], code, "{value}");
            assert_eq!(
                status,
                if code == "ORIGIN_FORBIDDEN" {
                    StatusCode::FORBIDDEN
                } else {
                    StatusCode::UNPROCESSABLE_ENTITY
                },
                "{value}"
            );
        }
    }
}
