//! DRAFT — r14w16-idx170 packet-only snippet. Not compiled in place.
//!
//! Target file (executor copies this content verbatim, then applies the
//! sibling edits below):
//!   modules/customer-authority/server/src/adapters/portal_enroll_http.rs
//!
//! Option A exact ingress for `POST /api/customer-portal/enroll`
//! (routes[170], r13w26-idx170 PATCH-PLAN Step 1). Dispatches `{action}` to
//! the two already-mounted native backends:
//!   - `signup` -> `PortalSignupHttpBackend` (bare `{token,user}` reply,
//!     429/503 mappings in `portal_signup_http::outcome_response`)
//!   - `accept` -> `PortalEnrollmentHttpBackend::Accept`
//!     (`{"data":{...,"portalUrl"}}`, portalUrl synthesized below)
//!     No new SQL, ports, pools, or env vars. Reserve/release HTTP routes are
//!     untouched and never gateway-pinned (REPORT G6).
//!
//! Required sibling edits (visibility only, zero logic change; all six are
//! currently private at basis and the probe pins that):
//!   - adapters/portal_enrollment_http.rs: `fn error_response` ->
//!     `pub(crate) fn error_response`; `fn session_cookie` ->
//!     `pub(crate) fn session_cookie`
//!   - adapters/portal_signup_http.rs: `fn outcome_response`,
//!     `fn failure_response`, `fn bounded_name`, `fn bounded_password`
//!     -> `pub(crate) fn ...`
//!     Already `pub(crate)` and reused as-is: `bounded`, `bounded_token`,
//!     `malformed`, `missing` (portal_enrollment_http).
//!
//! Wiring (executor, see REPORT.md):
//!   - adapters/mod.rs: add `pub mod portal_enroll_http;`
//!   - new public/portal_enroll.rs re-exporting this module's items plus
//!     `pub mod portal_enroll;` in public/mod.rs
//!   - composition merge inside the existing gate in
//!     platform/composition/src/private_development_api.rs (REPORT §4)
//!
//! Guard order (TS route.ts:39-46 parity, Host first):
//!   Host mismatch -> 404 NOT_FOUND; Origin mismatch -> 403
//!   ORIGIN_FORBIDDEN; wrong Content-Type -> 422 malformed; body over
//!   16000 bytes -> 413 BODY_TOO_LARGE; JSON syntax error -> 422
//!   INVALID_JSON; non-object / unknown action / shape bounds -> 422
//!   malformed (CUSTOMER_PORTAL_ENROLLMENT_REQUEST_INVALID); accept
//!   without a usable session cookie -> 401 CUSTOMER_PORTAL_SESSION_REQUIRED.
//!   No backend call happens before every applicable guard passes.
//!   NOTE: the 16000-byte limit is the TS `boundedPortalBody` bound. The
//!   sibling subpath `body()` uses 16384 and collapses oversize to 422, so
//!   this router deliberately reads the body itself instead of calling it.
//!   NOTE: shape errors diverge from TS by design (recorded decision):
//!   TS zod failures surface as 422 VALIDATION_FAILED (platform runtime
//!   http.ts errorResponse); no surviving test or component branch pins
//!   that code for this route, so the sibling Rust malformed code is used.

use crate::adapters::portal_enrollment_http::{
    PortalEnrollmentHttpBackend, PortalEnrollmentHttpCommand, PortalEnrollmentHttpRequest, bounded,
    bounded_token, error_response, malformed, missing, session_cookie,
};
use crate::adapters::portal_signup_http::{
    PortalSignupHttpBackend, PortalSignupHttpCommand, PortalSignupHttpRequest, bounded_name,
    bounded_password, failure_response, outcome_response,
};
use erpx_platform_runtime_server::public::http_support::{
    IntoResponse, Json, Request, Response, Router, State, StatusCode, body::to_bytes, header,
    routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::sync::Arc;

/// TS `boundedPortalBody(request, 16000)` bound, byte-exact.
const BODY_LIMIT: usize = 16_000;

pub struct PortalEnrollHttpState {
    /// Exact Account host serving the enrollment page (public target).
    pub host: String,
    /// Derived `https://{host}`; the only accepted `Origin` value.
    pub account_origin: String,
    pub signup_backend: Arc<dyn PortalSignupHttpBackend>,
    pub enrollment_backend: Arc<dyn PortalEnrollmentHttpBackend>,
    /// `https://{portal host}` for absolute `portalUrl`, else relative.
    pub portal_origin: Option<String>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_PORTAL_ENROLLMENT_CONFIGURATION_INVALID",
        "Use one exact Account origin.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the Account application origin.",
    )
}

/// Direct error reply for statuses `BusinessError` kinds cannot express
/// (413 has no `FailureKind`); mirrors the legal enroll `direct_error`.
fn direct_error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(serde_json::json!({"error": {"code": code, "message": message}})),
    )
        .into_response()
}

fn valid_portal_origin(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("https://") else {
        return false;
    };
    !rest.is_empty()
        && rest.chars().count() <= 253
        && !rest.contains('/')
        && !rest.contains('@')
        && !rest
            .chars()
            .any(|c| c.is_whitespace() || (c as u32) < 0x20 || (c as u32) == 0x7f)
}

/// Defensive percent-encoding for one path segment (`encodeURIComponent`
/// wire rules). `holdingSlug` is already identifier-validated in the domain
/// (non-empty, <= 200, no `/`, `\`, or controls), so this is the identity on
/// every reachable value; it keeps synthesis safe if validation ever loosens.
fn percent_encode_segment(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// TS accept reply: `{"data":{...accepted, portalUrl}}` where `portalUrl` is
/// `configuredProductHandoff("portal", path) ?? path`. Rust synthesis: the
/// absolute `https://{portal host}{path}` when composition resolved a portal
/// origin, else the relative path. All backend fields (bindingId,
/// holdingSlug, accepted) pass through untouched.
fn accept_reply(data: Value, portal_origin: Option<&str>) -> Value {
    let slug = data
        .get("holdingSlug")
        .and_then(Value::as_str)
        .unwrap_or("");
    let path = format!("/customer-portal/{}", percent_encode_segment(slug));
    let portal_url = match portal_origin {
        Some(origin) => format!("{origin}{path}"),
        None => path,
    };
    let mut data = data;
    if let Some(object) = data.as_object_mut() {
        object.insert("portalUrl".to_owned(), Value::String(portal_url));
    }
    serde_json::json!({"data": data})
}

/// Build the exact-ingress router. One Account host, both existing backends,
/// optional portal origin. Duplicate-host maps are impossible by
/// construction; empty/overlong hosts and malformed portal origins fail
/// with the sibling configuration code before any route is installed.
pub fn portal_enroll_router(
    host: String,
    signup_backend: Arc<dyn PortalSignupHttpBackend>,
    enrollment_backend: Arc<dyn PortalEnrollmentHttpBackend>,
    portal_origin: Option<String>,
) -> Result<Router, BusinessError> {
    if host.is_empty() || host.chars().count() > 253 {
        return Err(configuration_invalid());
    }
    if portal_origin
        .as_deref()
        .is_some_and(|origin| !valid_portal_origin(origin))
    {
        return Err(configuration_invalid());
    }
    let account_origin = format!("https://{host}");
    Ok(Router::new()
        .route("/api/customer-portal/enroll", post(enroll))
        .with_state(Arc::new(PortalEnrollHttpState {
            host,
            account_origin,
            signup_backend,
            enrollment_backend,
            portal_origin,
        })))
}

/// `POST /api/customer-portal/enroll`: guards in TS order, then `{action}`
/// dispatch to the existing backends. Signup reuses the signup HTTP
/// outcome/failure mapping verbatim (bare success, 429, both 503 delivery
/// messages, credential `Rejected` passthrough, `Business` kind->status).
/// Accept reuses the enrollment backend; its errors (session-required,
/// email-verified re-proof, invitation-unavailable) pass through with
/// status+code+message untouched.
async fn enroll(State(state): State<Arc<PortalEnrollHttpState>>, request: Request) -> Response {
    let headers = request.headers().clone();
    // 1. Host must be the configured Account host (TS 404 half; the gateway
    //    pin already routes only this host, this is defense in depth).
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty());
    if host != Some(state.host.as_str()) {
        return error_response(missing());
    }
    // 2. Origin must be the Account application origin. No native call may
    //    happen before this passes (integration-pinned: zero attempt rows).
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok());
    if origin != Some(state.account_origin.as_str()) {
        return error_response(origin_forbidden());
    }
    // 3. Content-Type must be application/json (sibling `body()` parity;
    //    TS checked no Content-Type — every real caller sends it, see REPORT).
    let content_type_ok = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|ct| ct.split(';').next().map(str::trim) == Some("application/json"));
    if !content_type_ok {
        return error_response(malformed());
    }
    // 4. Body <= 16000 bytes (TS bound; `to_bytes` with limit+1, legal-enroll
    //    pattern). Oversize is 413, never the siblings' collapsed 422.
    let bytes = match to_bytes(request.into_body(), BODY_LIMIT + 1).await {
        Ok(bytes) if bytes.len() <= BODY_LIMIT => bytes,
        _ => {
            return direct_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "BODY_TOO_LARGE",
                "The request body is too large.",
            );
        }
    };
    // 5. JSON syntax (TS 422 INVALID_JSON). Empty/non-UTF-8 bodies land here.
    let value: Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(_) => {
            return error_response(BusinessError::invalid("INVALID_JSON", "Invalid JSON."));
        }
    };
    if !value.is_object() {
        return error_response(malformed());
    }
    // 6. Discriminated `{action}` dispatch. Unknown/missing/non-string
    //    action is a shape error (422 malformed; TS zod gave VALIDATION_FAILED).
    match value.get("action").and_then(Value::as_str) {
        Some("signup") => {
            let token = match bounded_token(value.get("token")) {
                Ok(token) => token,
                Err(error) => return error_response(error),
            };
            let name = match bounded_name(value.get("name")) {
                Ok(name) => name,
                Err(error) => return error_response(error),
            };
            let password = match bounded_password(value.get("password")) {
                Ok(password) => password,
                Err(error) => return error_response(error),
            };
            let command = PortalSignupHttpCommand {
                token,
                name,
                password,
            };
            match state
                .signup_backend
                .execute(PortalSignupHttpRequest {
                    host: &state.host,
                    headers: &headers,
                    command,
                })
                .await
            {
                Ok(outcome) => outcome_response(outcome),
                Err(failure) => failure_response(failure),
            }
        }
        Some("accept") => {
            let token = match bounded_token(value.get("token")) {
                Ok(token) => token,
                Err(error) => return error_response(error),
            };
            // Session extraction before any backend call (zero-call 401).
            let session = match session_cookie(&headers) {
                Ok(session) => session,
                Err(error) => return error_response(error),
            };
            match state
                .enrollment_backend
                .execute(PortalEnrollmentHttpRequest {
                    host: &state.host,
                    headers: &headers,
                    command: PortalEnrollmentHttpCommand::Accept { token, session },
                })
                .await
            {
                Ok(data) => bounded(accept_reply(data, state.portal_origin.as_deref())),
                Err(error) => error_response(error),
            }
        }
        _ => error_response(malformed()),
    }
}
