//! Native public Customer Portal signup HTTP ingress.
//!
//! Transport facts only, mirroring `portal_enrollment_http`: one bounded
//! Account-origin path, one strict JSON body (`{token, name, password}` with
//! the retained TS zod bounds), and the retained TS outcome mapping —
//! better-auth sign-up shape on success, 429 past the attempt cap, and 503
//! `VERIFICATION_EMAIL_DELIVERY_FAILED` on the delivery branches. The
//! reserve/credential/delivery orchestration stays behind
//! [`PortalSignupHttpBackend`] (composition).
use crate::adapters::portal_enrollment_http::{body, bounded, bounded_token, malformed, missing};
use crate::application::portal_signup::{PortalSignupFailure, PortalSignupOutcome};
use crate::domain::portal_enrollment::{
    RATE_LIMIT_CODE, RATE_LIMIT_MESSAGE, VERIFICATION_CREATED_MESSAGE,
    VERIFICATION_DELIVERY_FAILED_CODE, VERIFICATION_UNCONFIRMED_MESSAGE,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, IntoResponse, Json, Request, Response, Router, State, StatusCode, header,
    routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type PortalSignupHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, PortalSignupFailure>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct PortalSignupHttpCommand {
    pub token: String,
    /// Trimmed at ingress (retained TS zod `.trim()`).
    pub name: String,
    pub password: String,
}

pub struct PortalSignupHttpRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub command: PortalSignupHttpCommand,
}

pub trait PortalSignupHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: PortalSignupHttpRequest<'a>,
    ) -> PortalSignupHttpFuture<'a, PortalSignupOutcome>;
}

pub struct PortalSignupHttpTarget {
    /// Exact Account origin host that serves the public enrollment page.
    pub host: String,
    pub backend: Arc<dyn PortalSignupHttpBackend>,
}

struct PortalSignupHttpState {
    targets: std::collections::BTreeMap<String, Arc<dyn PortalSignupHttpBackend>>,
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_body(code: &str, message: &str) -> Value {
    serde_json::json!({"error": {"code": code, "message": message}})
}

pub(crate) fn error_response(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(error_body(code, message))).into_response()
}

pub(crate) fn outcome_response(outcome: PortalSignupOutcome) -> Response {
    match outcome {
        PortalSignupOutcome::Created { user } => {
            // Retained TS passthrough: better-auth `{token: null, user}`.
            bounded(serde_json::json!({"token": null, "user": user}))
        }
        PortalSignupOutcome::RateLimited => error_response(
            StatusCode::TOO_MANY_REQUESTS,
            RATE_LIMIT_CODE,
            RATE_LIMIT_MESSAGE,
        ),
        PortalSignupOutcome::VerificationDeliveryFailed { created } => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            VERIFICATION_DELIVERY_FAILED_CODE,
            if created {
                VERIFICATION_CREATED_MESSAGE
            } else {
                VERIFICATION_UNCONFIRMED_MESSAGE
            },
        ),
    }
}

pub(crate) fn failure_response(failure: PortalSignupFailure) -> Response {
    match failure {
        PortalSignupFailure::Rejected {
            status,
            code,
            message,
        } => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST);
            error_response(status, &code, &message)
        }
        PortalSignupFailure::Business(error) => {
            error_response(status(error.kind), error.code, error.message)
        }
    }
}

/// Retained TS zod bounds, measured in Unicode scalars:
/// name trimmed 1..=100, password 12..=200. Runs before any reservation, so a
/// malformed body never consumes an enrollment attempt.
pub(crate) fn bounded_name(value: Option<&Value>) -> Result<String, BusinessError> {
    let name = value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| {
            let units = name.chars().count();
            (1..=100).contains(&units)
        })
        .ok_or_else(malformed)?;
    Ok(name.to_owned())
}

pub(crate) fn bounded_password(value: Option<&Value>) -> Result<String, BusinessError> {
    let password = value
        .and_then(Value::as_str)
        .filter(|password| {
            let units = password.chars().count();
            (12..=200).contains(&units)
        })
        .ok_or_else(malformed)?;
    Ok(password.to_owned())
}

pub fn portal_signup_http_router(
    targets: Vec<PortalSignupHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = std::collections::BTreeMap::new();
    for target in targets {
        if target.host.is_empty() || target.host.chars().count() > 253 {
            return Err(BusinessError::invalid(
                "CUSTOMER_PORTAL_ENROLLMENT_CONFIGURATION_INVALID",
                "Use one exact Account origin.",
            ));
        }
        if configured.insert(target.host, target.backend).is_some() {
            return Err(BusinessError::invalid(
                "CUSTOMER_PORTAL_ENROLLMENT_CONFIGURATION_INVALID",
                "Use one exact Account origin.",
            ));
        }
    }
    Ok(Router::new()
        .route("/api/customer-portal/enroll/signup", post(signup))
        .with_state(Arc::new(PortalSignupHttpState {
            targets: configured,
        })))
}

async fn signup(State(state): State<Arc<PortalSignupHttpState>>, request: Request) -> Response {
    let result = async {
        let host = request
            .headers()
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(missing)?;
        let backend = state
            .targets
            .get(host.as_str())
            .cloned()
            .ok_or_else(missing)?;
        let headers = request.headers().clone();
        let body = body(request).await?;
        let command = PortalSignupHttpCommand {
            token: bounded_token(body.get("token"))?,
            name: bounded_name(body.get("name"))?,
            password: bounded_password(body.get("password"))?,
        };
        backend
            .execute(PortalSignupHttpRequest {
                host: &host,
                headers: &headers,
                command,
            })
            .await
    }
    .await;
    match result {
        Ok(outcome) => outcome_response(outcome),
        Err(failure) => failure_response(failure),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn name_and_password_bounds_count_unicode_scalars() {
        assert!(bounded_name(Some(&json!("ก".repeat(100)))).is_ok());
        assert!(bounded_name(Some(&json!("ก".repeat(101)))).is_err());
        assert!(bounded_password(Some(&json!("😀".repeat(200)))).is_ok());
        assert!(bounded_password(Some(&json!("😀".repeat(201)))).is_err());
        assert!(bounded_password(Some(&json!("😀".repeat(12)))).is_ok());
        assert!(bounded_password(Some(&json!("😀".repeat(11)))).is_err());
    }
}
