//! Owner-local axum ingress for the anonymous public booking route:
//! `GET|POST /api/public/booking/{holding_slug}/{action}`.
//!
//! Mirrors the retained TypeScript route
//! (`products/booking/ui/src/routes/api/public/booking/[holdingSlug]/[action]/route.ts`)
//! guard for guard, then dispatches to the existing [`PmsHttpBackend`]
//! public-booking producers over [`crate::adapters::pms_http`] parsers:
//! pilot kill-switch, exact-Origin POST check, action allow-list,
//! `application/json` enforcement, the 120_000-byte bounded UTF-8 body,
//! JSON syntax gate, Cloudflare-edge client-IP keying, the per-action
//! and global rate limits, and the presented-token collapse. Success
//! and error responses alike carry `Cache-Control: private, no-store`,
//! `Referrer-Policy: no-referrer` and `X-Content-Type-Options: nosniff`.
//!
//! Registration is transport-only: composition binds one
//! [`PublicBookingTarget`] per Holding (registered Host, slug and exact
//! browser origin) and mounts [`public_booking_router`]; canonical
//! destination-link rewriting of `data` stays composition-side, exactly
//! as the sibling internal ingress returns raw owner data. No session,
//! cookie or staff authority is read or minted here.

use crate::adapters::pms_http::{
    PmsHttpBackend, PmsHttpBookingPaymentStatusRequest, PmsHttpCreateReservationRequest,
    PmsHttpPublicCancelRequest, PmsHttpPublicCatalogRequest, PmsHttpPublicChangeConfirmRequest,
    PmsHttpPublicChangeQuoteRequest, PmsHttpPublicDocumentRequest, PmsHttpPublicManageRequest,
    PmsHttpPublicOffersRequest, PmsHttpPublicQuoteRequest, PmsHttpPublicRateLimitRequest,
    PmsHttpPublicRecoverRequest, parse_create_reservation_command, parse_public_cancel_command,
    parse_public_change_confirm_command, parse_public_change_quote_command,
    parse_public_document_command, parse_public_manage_command, parse_public_offers_command,
    parse_public_quote_command, parse_public_recover_command,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

/// Retained bounded-body limit (`readBoundedPublicBookingBody`).
pub const PUBLIC_BODY_LIMIT: usize = 120_000;

/// POST actions accepted by the public route (retained `POST_ACTIONS`).
const POST_ACTIONS: [&str; 11] = [
    "availability",
    "quote",
    "reservations",
    "cancel",
    "change-quote",
    "change-confirm",
    "cancel-quote",
    "cancel-confirm",
    "manage",
    "recover",
    "document",
];
/// POST actions additionally bounded by the strict 5/min bucket.
const STRICT_ACTIONS: [&str; 5] = [
    "reservations",
    "recover",
    "cancel",
    "change-confirm",
    "cancel-confirm",
];

/// One registered Holding target for the public route. `origin` is the
/// exact browser origin (`https://{host}`), never inferred per request.
pub struct PublicBookingTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn PmsHttpBackend>,
}

struct StateInner {
    targets: BTreeMap<(String, String), PublicBookingTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_PUBLIC_BOOKING_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.len())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn state_from(targets: Vec<PublicBookingTarget>) -> Result<Arc<StateInner>, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&target.origin)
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

/// Router over one backend per registered Holding target.
pub fn public_booking_router(targets: Vec<PublicBookingTarget>) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/public/booking/{holding_slug}/{action}",
            get(public_get).post(public_post),
        )
        .with_state(state_from(targets)?))
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn page_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Page not found")
}
fn coming_soon() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "BOOKING_COMING_SOON",
        "Online booking is not available in the pilot",
    )
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the booking website",
    )
}
fn content_type_unsupported() -> BusinessError {
    BusinessError::invalid("CONTENT_TYPE_UNSUPPORTED", "Use booking JSON.")
}
fn body_too_large() -> BusinessError {
    BusinessError::invalid("BODY_TOO_LARGE", "Request is too large")
}
fn invalid_encoding() -> BusinessError {
    BusinessError::invalid("INVALID_ENCODING", "Request must contain valid UTF-8.")
}
fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Invalid request")
}
fn client_invalid() -> BusinessError {
    BusinessError::invalid("BOOKING_CLIENT_INVALID", "Use the booking website")
}
fn attempt_invalid() -> BusinessError {
    BusinessError::invalid("BOOKING_ATTEMPT_INVALID", "Invalid booking payment link")
}

/// Pilot kill-switch (`PMS_STRIPE_BOOKING_ENABLED=false`), mirroring the
/// retained route's per-request environment read.
fn kill_switch(raw: Option<&str>) -> bool {
    raw == Some("false")
}
fn booking_disabled() -> bool {
    kill_switch(std::env::var("PMS_STRIPE_BOOKING_ENABLED").ok().as_deref())
}

fn status(error: &BusinessError) -> StatusCode {
    match error.code {
        "PMS_RATE_LIMIT" => StatusCode::TOO_MANY_REQUESTS,
        "BODY_TOO_LARGE" => StatusCode::PAYLOAD_TOO_LARGE,
        "CONTENT_TYPE_UNSUPPORTED" => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        _ => match error.kind {
            FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
            FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
            FailureKind::Forbidden => StatusCode::FORBIDDEN,
            FailureKind::NotFound => StatusCode::NOT_FOUND,
            FailureKind::Conflict => StatusCode::CONFLICT,
            FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        },
    }
}

fn with_public_headers(mut response: Response) -> Response {
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn data_response(data: serde_json::Value) -> Response {
    with_public_headers((StatusCode::OK, Json(serde_json::json!({"data": data}))).into_response())
}

fn error_response(error: BusinessError) -> Response {
    with_public_headers(
        (
            status(&error),
            Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
        )
            .into_response(),
    )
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

fn target<'a>(
    state: &'a StateInner,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PublicBookingTarget, BusinessError> {
    let host = header_value(headers, header::HOST)
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// Only the Cloudflare edge address may key a rate-limit bucket; a
/// client-supplied forwarding chain must not rotate buckets. Absent
/// (local dev) keeps the historical `local` bucket; a malformed value
/// fails closed (retained `clientIp`).
fn client_ip(headers: &HeaderMap) -> Result<String, BusinessError> {
    let cf_name = HeaderName::from_static("cf-connecting-ip");
    let count = headers.get_all(&cf_name).iter().count();
    if count > 1 {
        // A duplicated header reads as a joined forwarding chain.
        return Err(client_invalid());
    }
    let ip = header_value(headers, cf_name)
        .map(|value| value.trim().to_owned())
        .unwrap_or_else(|| "local".to_owned());
    if ip.len() > 200
        || ip
            .chars()
            .any(|ch| ch.is_whitespace() || ch == ',' || ch.is_control())
    {
        return Err(client_invalid());
    }
    Ok(ip)
}

/// Presented Bearer token with the retained collapse: the RFC 6750
/// scheme is case-insensitive, anything else stays empty, and a value
/// over the 200-unit cap or bearing whitespace/control collapses to
/// the same empty token the owner port refuses.
fn presented_token(headers: &HeaderMap) -> String {
    let Some(raw) = header_value(headers, header::AUTHORIZATION) else {
        return String::new();
    };
    let presented = match raw.split_once([' ', '\t']) {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("bearer") => rest.trim(),
        _ => "",
    };
    if utf16_len(presented) > 200
        || presented
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return String::new();
    }
    presented.to_owned()
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let hex = |byte: u8| -> Result<u8, BusinessError> {
                    match byte {
                        b'0'..=b'9' => Ok(byte - b'0'),
                        b'a'..=b'f' => Ok(byte - b'a' + 10),
                        b'A'..=b'F' => Ok(byte - b'A' + 10),
                        _ => Err(attempt_invalid()),
                    }
                };
                let high = *bytes.get(index + 1).ok_or_else(attempt_invalid)?;
                let low = *bytes.get(index + 2).ok_or_else(attempt_invalid)?;
                out.push((hex(high)? << 4) | hex(low)?);
                index += 3;
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| attempt_invalid())
}

/// Exactly one non-empty `attempt` value, capped at 200 UTF-16 units
/// with no whitespace/control characters (retained poll guard). Other
/// query names are ignored, like `searchParams.getAll`.
fn attempt_from_query(query: Option<&str>) -> Result<String, BusinessError> {
    let Some(query) = query else {
        return Err(attempt_invalid());
    };
    let mut attempt: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(name).ok().as_deref() != Some("attempt") {
            continue;
        }
        if attempt.is_some() {
            return Err(attempt_invalid());
        }
        attempt = Some(percent_decode(value)?);
    }
    let attempt = attempt.ok_or_else(attempt_invalid)?;
    if attempt.is_empty()
        || utf16_len(&attempt) > 200
        || attempt
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(attempt_invalid());
    }
    Ok(attempt)
}

async fn rate_limit(
    target: &PublicBookingTarget,
    headers: &HeaderMap,
    key: String,
    limit: i64,
) -> Result<(), BusinessError> {
    target
        .backend
        .booking_rate_limit(PmsHttpPublicRateLimitRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            key,
            limit,
        })
        .await?;
    Ok(())
}

async fn get_inner(
    state: &StateInner,
    slug: &str,
    action: &str,
    request: Request,
) -> Result<serde_json::Value, BusinessError> {
    if booking_disabled() {
        return Err(coming_soon());
    }
    let headers = request.headers().clone();
    if action == "reservations" {
        let attempt = attempt_from_query(request.uri().query())?;
        let target = target(state, &headers, slug)?;
        let ip = client_ip(&headers)?;
        rate_limit(
            target,
            &headers,
            format!("public:reservations-poll:{ip}"),
            60,
        )
        .await?;
        return Ok(target
            .backend
            .booking_payment_status(PmsHttpBookingPaymentStatusRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                attempt,
            })
            .await?
            .data);
    }
    if action != "catalog" {
        return Err(page_not_found());
    }
    let target = target(state, &headers, slug)?;
    let ip = client_ip(&headers)?;
    rate_limit(target, &headers, format!("public:catalog:{ip}"), 60).await?;
    Ok(target
        .backend
        .public_catalog(PmsHttpPublicCatalogRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
        })
        .await?
        .data)
}

async fn public_get(
    State(state): State<Arc<StateInner>>,
    Path((slug, action)): Path<(String, String)>,
    request: Request,
) -> Response {
    match get_inner(&state, &slug, &action, request).await {
        Ok(data) => data_response(data),
        Err(error) => error_response(error),
    }
}

async fn post_inner(
    state: &StateInner,
    slug: &str,
    action: &str,
    request: Request,
) -> Result<serde_json::Value, BusinessError> {
    if booking_disabled() {
        return Err(coming_soon());
    }
    let headers = request.headers().clone();
    let target = target(state, &headers, slug)?;
    if header_value(&headers, header::ORIGIN).as_deref() != Some(target.origin.as_str()) {
        return Err(origin_forbidden());
    }
    if !POST_ACTIONS.contains(&action) {
        return Err(page_not_found());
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
    let bytes = to_bytes(request.into_body(), PUBLIC_BODY_LIMIT)
        .await
        .map_err(|_| body_too_large())?;
    let text = std::str::from_utf8(&bytes).map_err(|_| invalid_encoding())?;
    serde_json::from_str::<serde_json::Value>(text).map_err(|_| invalid_json())?;
    let ip = client_ip(&headers)?;
    rate_limit(
        target,
        &headers,
        format!("public:{action}:{ip}"),
        if STRICT_ACTIONS.contains(&action) {
            5
        } else {
            60
        },
    )
    .await?;
    rate_limit(
        target,
        &headers,
        format!("global:{action}"),
        if action == "recover" { 100 } else { 1000 },
    )
    .await?;
    let token = presented_token(&headers);
    let key_header = header_value(&headers, HeaderName::from_static("idempotency-key"));
    let reply = match action {
        "availability" => {
            let (search, property_id) = parse_public_offers_command(&bytes)?;
            target
                .backend
                .public_offers(PmsHttpPublicOffersRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    search,
                    property_id,
                })
                .await?
        }
        "quote" => {
            let (property_id, raw) = parse_public_quote_command(&bytes)?;
            target
                .backend
                .public_quote(PmsHttpPublicQuoteRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    property_id: &property_id,
                    raw,
                })
                .await?
        }
        "reservations" => {
            let (raw, idempotency_key) =
                parse_create_reservation_command(&bytes, key_header.as_deref())?;
            target
                .backend
                .create_reservation(PmsHttpCreateReservationRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    raw,
                    idempotency_key,
                })
                .await?
        }
        "manage" => {
            parse_public_manage_command(&bytes)?;
            target
                .backend
                .public_manage(PmsHttpPublicManageRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    token,
                })
                .await?
        }
        "document" => {
            let document_id = parse_public_document_command(&bytes)?;
            target
                .backend
                .public_document(PmsHttpPublicDocumentRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    token,
                    document_id,
                })
                .await?
        }
        "change-quote" | "cancel-quote" => {
            let raw = parse_public_change_quote_command(&bytes)?;
            target
                .backend
                .public_change_quote(PmsHttpPublicChangeQuoteRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    kind: if action == "change-quote" {
                        "change"
                    } else {
                        "cancel"
                    },
                    token,
                    raw,
                })
                .await?
        }
        "change-confirm" | "cancel-confirm" => {
            let (proposal_token, idempotency_key) =
                parse_public_change_confirm_command(&bytes, key_header.as_deref())?;
            target
                .backend
                .public_change_confirm(PmsHttpPublicChangeConfirmRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    kind: if action.starts_with("cancel") {
                        "cancel"
                    } else {
                        "change"
                    },
                    token,
                    proposal_token,
                    idempotency_key,
                })
                .await?
        }
        "cancel" => {
            parse_public_cancel_command(&bytes)?;
            target
                .backend
                .public_cancel(PmsHttpPublicCancelRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    token,
                })
                .await?
        }
        "recover" => {
            let (number, email) = parse_public_recover_command(&bytes)?;
            target
                .backend
                .public_recover(PmsHttpPublicRecoverRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    number,
                    email,
                })
                .await?
        }
        _ => return Err(page_not_found()),
    };
    Ok(reply.data)
}

async fn public_post(
    State(state): State<Arc<StateInner>>,
    Path((slug, action)): Path<(String, String)>,
    request: Request,
) -> Response {
    match post_inner(&state, &slug, &action, request).await {
        Ok(data) => data_response(data),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::pms_http::{PmsHttpFuture, PmsHttpResponse};
    use std::sync::Mutex;

    #[derive(Clone, Default)]
    struct FakeBackend {
        calls: Arc<Mutex<Vec<String>>>,
    }

    impl FakeBackend {
        fn record(&self, call: String) {
            self.calls.lock().unwrap().push(call);
        }
        fn reply<'a>(&'a self, data: serde_json::Value) -> PmsHttpFuture<'a, PmsHttpResponse> {
            Box::pin(async move {
                Ok(crate::adapters::pms_http::PmsHttpResponse {
                    data,
                    context: serde_json::json!({}),
                })
            })
        }
    }

    impl PmsHttpBackend for FakeBackend {
        fn read<'a>(
            &'a self,
            _request: crate::adapters::pms_http::PmsHttpReadRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            self.record("read".into());
            self.reply(serde_json::json!({}))
        }
        fn booking_rate_limit<'a>(
            &'a self,
            request: PmsHttpPublicRateLimitRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            self.record(format!("rate:{}:{}", request.key, request.limit));
            self.reply(serde_json::json!({}))
        }
        fn public_catalog<'a>(
            &'a self,
            _request: PmsHttpPublicCatalogRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            self.record("catalog".into());
            self.reply(serde_json::json!([{"id": "hotel-1"}]))
        }
        fn booking_payment_status<'a>(
            &'a self,
            request: PmsHttpBookingPaymentStatusRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            self.record(format!("status:{}", request.attempt));
            self.reply(serde_json::json!({"status": "pending"}))
        }
        fn public_offers<'a>(
            &'a self,
            _request: PmsHttpPublicOffersRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            self.record("offers".into());
            self.reply(serde_json::json!({"offers": []}))
        }
        fn create_reservation<'a>(
            &'a self,
            request: PmsHttpCreateReservationRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            self.record(format!("create:{}", request.idempotency_key));
            self.reply(serde_json::json!({"id": "res-1"}))
        }
        fn public_manage<'a>(
            &'a self,
            request: PmsHttpPublicManageRequest<'a>,
        ) -> PmsHttpFuture<'a, PmsHttpResponse> {
            self.record(format!("manage:{}", request.token));
            self.reply(serde_json::json!({"id": "res-1"}))
        }
    }

    fn fake_state(backend: FakeBackend) -> Arc<StateInner> {
        state_from(vec![PublicBookingTarget {
            host: "acme.example".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example".into(),
            backend: Arc::new(backend),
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
        ];
        headers.extend_from_slice(extra);
        request(uri, &headers, body)
    }

    async fn response_full(response: Response) -> (StatusCode, HeaderMap, serde_json::Value) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 16 * 1024).await.unwrap();
        (status, headers, serde_json::from_slice(&bytes).unwrap())
    }

    fn calls_of(backend: &FakeBackend) -> Vec<String> {
        backend.calls.lock().unwrap().clone()
    }

    #[test]
    fn router_rejects_empty_duplicate_and_bad_origin_targets() {
        let target = |origin: &str| PublicBookingTarget {
            host: "acme.example".into(),
            holding_slug: "acme".into(),
            origin: origin.into(),
            backend: Arc::new(FakeBackend::default()),
        };
        assert!(public_booking_router(vec![target("https://acme.example")]).is_ok());
        assert!(public_booking_router(vec![]).is_err());
        assert!(
            public_booking_router(vec![
                target("https://acme.example"),
                target("https://acme.example")
            ])
            .is_err()
        );
        assert!(public_booking_router(vec![target("http://acme.example")]).is_err());
    }

    #[tokio::test]
    async fn get_catalog_rate_limits_then_serves_data_with_headers() {
        let backend = FakeBackend::default();
        let state = fake_state(backend.clone());
        let response = public_get(
            State(state),
            Path(("acme".into(), "catalog".into())),
            request("/api/public/booking/acme/catalog", &[], ""),
        )
        .await;
        let (status, headers, value) = response_full(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value, serde_json::json!({"data": [{"id": "hotel-1"}]}));
        assert_eq!(
            headers.get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(headers.get(header::REFERRER_POLICY).unwrap(), "no-referrer");
        assert_eq!(
            calls_of(&backend),
            ["rate:public:catalog:local:60", "catalog"]
        );
    }

    #[tokio::test]
    async fn get_unknown_action_and_bad_poll_fail_before_backend() {
        let backend = FakeBackend::default();
        let state = fake_state(backend.clone());
        let response = public_get(
            State(state.clone()),
            Path(("acme".into(), "quote".into())),
            request("/api/public/booking/acme/quote", &[], ""),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");

        for uri in [
            "/api/public/booking/acme/reservations",
            "/api/public/booking/acme/reservations?attempt=",
            "/api/public/booking/acme/reservations?attempt=a&attempt=b",
        ] {
            let response = public_get(
                State(state.clone()),
                Path(("acme".into(), "reservations".into())),
                request(uri, &[], ""),
            )
            .await;
            let (status, _, value) = response_full(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{uri}");
            assert_eq!(value["error"]["code"], "BOOKING_ATTEMPT_INVALID", "{uri}");
        }
        assert!(calls_of(&backend).is_empty());

        let response = public_get(
            State(state),
            Path(("acme".into(), "reservations".into())),
            request(
                "/api/public/booking/acme/reservations?attempt=pay-1.sig",
                &[("cf-connecting-ip", "203.0.113.7")],
                "",
            ),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["status"], "pending");
        assert_eq!(
            calls_of(&backend),
            [
                "rate:public:reservations-poll:203.0.113.7:60",
                "status:pay-1.sig"
            ]
        );
    }

    #[tokio::test]
    async fn post_availability_records_both_rate_limits() {
        let backend = FakeBackend::default();
        let state = fake_state(backend.clone());
        let response = public_post(
            State(state),
            Path(("acme".into(), "availability".into())),
            post_request(
                "/api/public/booking/acme/availability",
                r#"{"search":{"arrival":"2026-11-01"}}"#,
                &[],
            ),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(
            calls_of(&backend),
            [
                "rate:public:availability:local:60",
                "rate:global:availability:1000",
                "offers"
            ]
        );
    }

    #[tokio::test]
    async fn post_guards_fail_closed_before_backend() {
        let backend = FakeBackend::default();
        let state = fake_state(backend.clone());

        let bad_origin = request(
            "/api/public/booking/acme/availability",
            &[
                ("origin", "https://evil.example"),
                ("content-type", "application/json"),
            ],
            "{}",
        );
        let response = public_post(
            State(state.clone()),
            Path(("acme".into(), "availability".into())),
            bad_origin,
        )
        .await;
        let (status, headers, value) = response_full(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "ORIGIN_FORBIDDEN");
        assert_eq!(
            headers.get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );

        let response = public_post(
            State(state.clone()),
            Path(("acme".into(), "nope".into())),
            post_request("/api/public/booking/acme/nope", "{}", &[]),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOT_FOUND");

        let wrong_type = request(
            "/api/public/booking/acme/availability",
            &[
                ("origin", "https://acme.example"),
                ("content-type", "text/plain"),
            ],
            "{}",
        );
        let response = public_post(
            State(state.clone()),
            Path(("acme".into(), "availability".into())),
            wrong_type,
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(value["error"]["code"], "CONTENT_TYPE_UNSUPPORTED");

        let response = public_post(
            State(state.clone()),
            Path(("acme".into(), "availability".into())),
            post_request("/api/public/booking/acme/availability", "{x", &[]),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "INVALID_JSON");

        assert!(calls_of(&backend).is_empty());
    }

    #[tokio::test]
    async fn post_reservations_uses_strict_limit_and_idempotency_key() {
        let backend = FakeBackend::default();
        let state = fake_state(backend.clone());
        let response = public_post(
            State(state),
            Path(("acme".into(), "reservations".into())),
            post_request(
                "/api/public/booking/acme/reservations",
                r#"{"propertyId":"hotel-1"}"#,
                &[("idempotency-key", "res-key-1")],
            ),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::OK, "{value}");
        assert_eq!(
            calls_of(&backend),
            [
                "rate:public:reservations:local:5",
                "rate:global:reservations:1000",
                "create:res-key-1"
            ]
        );
    }

    #[tokio::test]
    async fn post_manage_collapses_oversized_and_foreign_tokens() {
        let backend = FakeBackend::default();
        let state = fake_state(backend.clone());
        let long = format!("Bearer {}", "a".repeat(201));
        for (authorization, expected) in [
            ("Bearer tok-1".to_owned(), "manage:tok-1"),
            ("bearer tok-2".to_owned(), "manage:tok-2"),
            (long, "manage:"),
            ("Basic tok-3".to_owned(), "manage:"),
            ("Bearer has space".to_owned(), "manage:"),
        ] {
            let response = public_post(
                State(state.clone()),
                Path(("acme".into(), "manage".into())),
                post_request(
                    "/api/public/booking/acme/manage",
                    "{}",
                    &[("authorization", &authorization)],
                ),
            )
            .await;
            let (status, _, value) = response_full(response).await;
            assert_eq!(status, StatusCode::OK, "{value}");
            assert_eq!(
                calls_of(&backend).last().map(String::as_str),
                Some(expected),
                "{authorization}"
            );
        }
    }

    #[tokio::test]
    async fn post_body_over_limit_is_413() {
        let backend = FakeBackend::default();
        let state = fake_state(backend.clone());
        let big = "a".repeat(super::PUBLIC_BODY_LIMIT + 1);
        let response = public_post(
            State(state),
            Path(("acme".into(), "availability".into())),
            post_request("/api/public/booking/acme/availability", &big, &[]),
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(value["error"]["code"], "BODY_TOO_LARGE");
        assert!(calls_of(&backend).is_empty());
    }

    #[tokio::test]
    async fn post_invalid_utf8_is_422() {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let backend = FakeBackend::default();
        let state = fake_state(backend.clone());
        let mut bytes = br#"{"propertyId":"hotel-1","guest":{"name":"MalformedGuest"}}"#.to_vec();
        let marker = b"MalformedGuest";
        let start = bytes
            .windows(marker.len())
            .position(|w| w == marker)
            .unwrap();
        bytes[start] = 0xff;
        let request = Request::builder()
            .header(header::HOST, "acme.example")
            .header(header::ORIGIN, "https://acme.example")
            .header(header::CONTENT_TYPE, "application/json")
            .uri("/api/public/booking/acme/reservations")
            .body(Body::from(bytes))
            .unwrap();
        let response = public_post(
            State(state),
            Path(("acme".into(), "reservations".into())),
            request,
        )
        .await;
        let (status, _, value) = response_full(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(value["error"]["code"], "INVALID_ENCODING");
        assert!(calls_of(&backend).is_empty());
    }

    #[test]
    fn pure_guards_pin_client_token_attempt_and_kill_switch() {
        let mut headers = HeaderMap::new();
        assert_eq!(client_ip(&headers).unwrap(), "local");
        headers.insert(
            HeaderName::from_static("cf-connecting-ip"),
            HeaderValue::from_static(" 203.0.113.7 "),
        );
        assert_eq!(client_ip(&headers).unwrap(), "203.0.113.7");
        headers.insert(
            HeaderName::from_static("cf-connecting-ip"),
            HeaderValue::from_static("203.0.113.7, 198.51.100.2"),
        );
        assert_eq!(
            client_ip(&headers).unwrap_err().code,
            "BOOKING_CLIENT_INVALID"
        );
        let mut headers = HeaderMap::new();
        headers.append(
            HeaderName::from_static("cf-connecting-ip"),
            HeaderValue::from_static("203.0.113.7"),
        );
        headers.append(
            HeaderName::from_static("cf-connecting-ip"),
            HeaderValue::from_static("198.51.100.2"),
        );
        assert_eq!(
            client_ip(&headers).unwrap_err().code,
            "BOOKING_CLIENT_INVALID"
        );

        let mut headers = HeaderMap::new();
        headers.insert("authorization", HeaderValue::from_static("BEARER tok-9"));
        assert_eq!(presented_token(&headers), "tok-9");
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer"));
        assert_eq!(presented_token(&headers), "");

        assert_eq!(
            attempt_from_query(Some("attempt=pay-1.sig&other=1")).unwrap(),
            "pay-1.sig"
        );
        assert_eq!(attempt_from_query(Some("attempt=%70ay")).unwrap(), "pay");
        for bad in [None, Some(""), Some("attempt="), Some("attempt=a b")] {
            assert_eq!(
                attempt_from_query(bad).unwrap_err().code,
                "BOOKING_ATTEMPT_INVALID",
                "{bad:?}"
            );
        }

        assert!(kill_switch(Some("false")));
        assert!(!kill_switch(Some("true")));
        assert!(!kill_switch(None));
    }
}
