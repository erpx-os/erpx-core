use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use erpx_platform_shared_server::edge_identity::{ENV_KEY, EdgeKey, HEADER};
use std::{
    net::IpAddr,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

const CF: &str = "cf-connecting-ip";
const PUBLIC: &str = "x-erpx-public-ip";

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Booking,
    Submission,
    Presentation,
}

struct Gate {
    key: Option<Arc<EdgeKey>>,
    kind: Kind,
}

pub(super) fn key_from_env() -> Result<Option<Arc<EdgeKey>>, &'static str> {
    match std::env::var(ENV_KEY) {
        Ok(raw) => EdgeKey::from_hex(&raw)
            .map(|key| Some(Arc::new(key)))
            .ok_or("PRIVATE_API_EDGE_IDENTITY_KEY_INVALID"),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => Err("PRIVATE_API_EDGE_IDENTITY_KEY_INVALID"),
    }
}

pub(super) fn wrap(router: Router, key: Option<Arc<EdgeKey>>, kind: Kind) -> Router {
    router.layer(middleware::from_fn_with_state(
        Arc::new(Gate { key, kind }),
        gate,
    ))
}

pub(super) fn strip_public_identity(request: &mut Request) {
    if !scoped(request.uri().path()) {
        return;
    }
    let headers = request.headers_mut();
    headers.remove(HeaderName::from_static(CF));
    headers.remove(HeaderName::from_static(PUBLIC));
    headers.remove(HeaderName::from_static(HEADER));
}

fn scoped(path: &str) -> bool {
    path.starts_with("/api/public/booking/")
        || path.starts_with("/api/public/marketing/")
        || (path.starts_with("/api/v1/holdings/") && path.contains("/marketing/public-forms/"))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn unique<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?.to_str().ok()?;
    if values.next().is_some() {
        return None;
    }
    Some(first)
}

fn deny(code: &'static str) -> Response {
    (
        StatusCode::FORBIDDEN,
        Json(serde_json::json!({"error": {"code": code, "message": "Forbidden"}})),
    )
        .into_response()
}

fn claimed(gate: &Gate) -> Option<HeaderName> {
    match gate.kind {
        Kind::Booking => Some(HeaderName::from_static(CF)),
        Kind::Submission => Some(HeaderName::from_static(PUBLIC)),
        Kind::Presentation => None,
    }
}

fn other(gate: &Gate) -> HeaderName {
    match gate.kind {
        Kind::Booking | Kind::Presentation => HeaderName::from_static(PUBLIC),
        Kind::Submission => HeaderName::from_static(CF),
    }
}

fn strip_all(headers: &mut HeaderMap) {
    headers.remove(HeaderName::from_static(CF));
    headers.remove(HeaderName::from_static(PUBLIC));
    headers.remove(HeaderName::from_static(HEADER));
}

fn path_and_query(request: &Request) -> Option<String> {
    request
        .uri()
        .path_and_query()
        .map(|value| value.as_str().to_owned())
}

fn verified(gate: &Gate, request: &Request) -> Option<String> {
    let key = gate.key.as_ref()?;
    let claimed_name = claimed(gate)?;
    let headers = request.headers();
    let other_name = other(gate);
    if headers.get_all(&other_name).iter().count() != 0 {
        return None;
    }
    let raw = unique(headers, &claimed_name)?.trim();
    let ip: IpAddr = raw.parse().ok()?;
    let proof = unique(headers, &HeaderName::from_static(HEADER))?;
    let authority = unique(headers, &header::HOST).filter(|value| !value.is_empty())?;
    let target = path_and_query(request)?;
    if key.verify(
        request.method().as_str(),
        authority,
        &target,
        ip,
        now_secs(),
        proof,
    ) {
        Some(ip.to_string())
    } else {
        None
    }
}

async fn gate(State(state): State<Arc<Gate>>, mut request: Request, next: Next) -> Response {
    let proof_name = HeaderName::from_static(HEADER);
    let proof_count = request.headers().get_all(&proof_name).iter().count();
    if proof_count > 0 {
        let Some(ip) = verified(&state, &request) else {
            return deny("EDGE_PROOF_INVALID");
        };
        let Some(claimed_name) = claimed(&state) else {
            return deny("EDGE_PROOF_INVALID");
        };
        strip_all(request.headers_mut());
        let Ok(value) = HeaderValue::from_str(&ip) else {
            return deny("EDGE_PROOF_INVALID");
        };
        request.headers_mut().insert(claimed_name, value);
        return next.run(request).await;
    }
    strip_all(request.headers_mut());
    if state.key.is_some() && claimed(&state).is_some() {
        return deny("EDGE_IDENTITY_REQUIRED");
    }
    next.run(request).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Method, Request as HttpRequest},
        routing::{get, post},
    };
    use std::net::Ipv4Addr;
    use tower::ServiceExt;

    const HOST: &str = "Acme.Jesadakorn.com:443";
    const BOOKING: &str = "/api/public/booking/acme/availability?x=1";
    const SUBMIT: &str = "/api/v1/holdings/acme/marketing/public-forms/form-1/submissions";
    const PRESENT: &str = "/api/v1/holdings/acme/marketing/public-forms/form-1/presentation";

    fn key() -> Arc<EdgeKey> {
        Arc::new(
            EdgeKey::from_hex("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f")
                .unwrap(),
        )
    }

    fn ip() -> IpAddr {
        IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7))
    }

    fn proof(method: &str, host: &str, target: &str) -> String {
        key().sign(method, host, target, ip(), now_secs())
    }

    fn request(
        method: Method,
        target: &str,
        host: Option<&str>,
        headers: &[(&str, String)],
    ) -> Request {
        let mut builder = HttpRequest::builder().method(method).uri(target);
        if let Some(host) = host {
            builder = builder.header(header::HOST, host);
        }
        for (name, value) in headers {
            builder = builder.header(*name, value);
        }
        builder.body(Body::empty()).unwrap()
    }

    async fn echo(request: Request) -> String {
        let read = |name: &HeaderName| unique(request.headers(), name).unwrap_or("-").to_owned();
        format!(
            "{}|{}|{}",
            read(&HeaderName::from_static(CF)),
            read(&HeaderName::from_static(PUBLIC)),
            read(&HeaderName::from_static(HEADER))
        )
    }

    fn booking(key: Option<Arc<EdgeKey>>) -> Router {
        wrap(
            Router::new().route("/api/public/booking/{slug}/{action}", get(echo).post(echo)),
            key,
            Kind::Booking,
        )
    }

    fn submission(key: Option<Arc<EdgeKey>>) -> Router {
        wrap(
            Router::new().route(
                "/api/v1/holdings/{holding_slug}/marketing/public-forms/{form_id}/submissions",
                post(echo),
            ),
            key,
            Kind::Submission,
        )
    }

    fn presentation(key: Option<Arc<EdgeKey>>) -> Router {
        wrap(
            Router::new().route(
                "/api/v1/holdings/{holding_slug}/marketing/public-forms/{form_id}/presentation",
                get(echo),
            ),
            key,
            Kind::Presentation,
        )
    }

    async fn call(app: Router, request: Request) -> (StatusCode, String) {
        let response = app.oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn booking_signed_exact_host_passes() {
        for method in [Method::GET, Method::POST] {
            let request = request(
                method.clone(),
                BOOKING,
                Some(HOST),
                &[
                    (CF, ip().to_string()),
                    (HEADER, proof(method.as_str(), HOST, BOOKING)),
                ],
            );
            let (status, body) = call(booking(Some(key())), request).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body, "203.0.113.7|-|-", "{method}");
        }
    }

    #[tokio::test]
    async fn booking_host_must_match_signed_bytes() {
        let request = request(
            Method::POST,
            BOOKING,
            Some("acme.jesadakorn.com:443"),
            &[
                (CF, ip().to_string()),
                (HEADER, proof("POST", HOST, BOOKING)),
            ],
        );
        let (status, body) = call(booking(Some(key())), request).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("EDGE_PROOF_INVALID"), "{body}");
    }

    #[tokio::test]
    async fn booking_unsigned_denied_when_keyed() {
        for method in [Method::GET, Method::POST] {
            let request = request(
                method.clone(),
                BOOKING,
                Some(HOST),
                &[(CF, ip().to_string())],
            );
            let (status, body) = call(booking(Some(key())), request).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method}");
            assert!(body.contains("EDGE_IDENTITY_REQUIRED"), "{body}");
        }
    }

    #[tokio::test]
    async fn booking_unsigned_stripped_without_key() {
        let request = request(Method::POST, BOOKING, Some(HOST), &[(CF, ip().to_string())]);
        let (status, body) = call(booking(None), request).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "-|-|-");
    }

    #[tokio::test]
    async fn submission_signed_public_ip_passes() {
        let request = request(
            Method::POST,
            SUBMIT,
            Some(HOST),
            &[
                (PUBLIC, ip().to_string()),
                (HEADER, proof("POST", HOST, SUBMIT)),
            ],
        );
        let (status, body) = call(submission(Some(key())), request).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "-|203.0.113.7|-");
    }

    #[tokio::test]
    async fn submission_other_ip_header_rejected() {
        let request = request(
            Method::POST,
            SUBMIT,
            Some(HOST),
            &[
                (CF, ip().to_string()),
                (PUBLIC, ip().to_string()),
                (HEADER, proof("POST", HOST, SUBMIT)),
            ],
        );
        let (status, body) = call(submission(Some(key())), request).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("EDGE_PROOF_INVALID"), "{body}");
    }

    #[tokio::test]
    async fn presentation_unsigned_passes_forged_proof_denied() {
        let plain = request(Method::GET, PRESENT, Some(HOST), &[(CF, ip().to_string())]);
        let (status, body) = call(presentation(Some(key())), plain).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "-|-|-");
        let forged = request(
            Method::GET,
            PRESENT,
            Some(HOST),
            &[(HEADER, proof("GET", HOST, PRESENT))],
        );
        let (status, body) = call(presentation(Some(key())), forged).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("EDGE_PROOF_INVALID"), "{body}");
    }

    #[test]
    fn strip_scope_limited_to_public_shapes() {
        let mut booking = request(
            Method::POST,
            BOOKING,
            Some(HOST),
            &[
                (CF, ip().to_string()),
                (PUBLIC, ip().to_string()),
                (HEADER, proof("POST", HOST, BOOKING)),
            ],
        );
        strip_public_identity(&mut booking);
        assert!(unique(booking.headers(), &HeaderName::from_static(CF)).is_none());
        assert!(unique(booking.headers(), &HeaderName::from_static(PUBLIC)).is_none());
        assert!(unique(booking.headers(), &HeaderName::from_static(HEADER)).is_none());
        let mut auth = request(
            Method::POST,
            "/api/auth/sign-in/email",
            Some(HOST),
            &[(CF, ip().to_string())],
        );
        strip_public_identity(&mut auth);
        assert_eq!(
            unique(auth.headers(), &HeaderName::from_static(CF)),
            Some("203.0.113.7")
        );
    }
}
