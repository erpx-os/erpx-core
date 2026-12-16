//! HTTP shell for `GET /legal-portal/continue` on the account host.
//!
//! Maps [`ContinuationOutcome`] from
//! [`legal_enrollment_continue_request`] to the retired TS page wire
//! shape (`adapters/enrollment-continuation.ts:19-32`): plain-text
//! 404/405/422 refusals, empty-body 303 redirects, and the shared
//! JSON error envelope for propagated failures (the expired-share
//! `LEGAL_SHARE_UNAVAILABLE` 404 included). Every response carries
//! the TS page headers. The route is registered with
//! `routing::any` so the decision owner — not axum — orders guard
//! (404) before method (405); a `get(...)` route would answer axum's
//! own 405 before the guard could run.

use std::sync::Arc;

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Request, Response, Router, State, StatusCode,
    header, routing,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

use crate::adapters::native_r3_legal_portal_enroll::PortalEnrollmentRecheck;
use crate::application::legal_enrollment_continuation::{
    ContinuationAuthority, ContinuationHandoff, ContinuationOutcome, ContinuationRequest,
    legal_enrollment_continue_request,
};
use crate::domain::legal_enrollment_continuation::{CONTINUATION_PATH, bare_origin};

/// Composition-resolved page configuration: the exact configured
/// account origin (`configuredProductOrigin('account')`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContinuationPageConfig {
    pub account_origin: String,
}

struct ContinuationPageState {
    account_origin: String,
    account_host: String,
    authority: Arc<dyn ContinuationAuthority>,
    handoff: Arc<dyn ContinuationHandoff>,
    recheck: Arc<dyn PortalEnrollmentRecheck>,
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn config_invalid() -> BusinessError {
    invalid(
        "LEGAL_PORTAL_CONFIG_INVALID",
        "Use an exact configured account origin.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PORTAL_UNAVAILABLE",
        "The native Legal portal is unavailable.",
    )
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

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn page_headers(response: &mut Response) {
    let headers = response.headers_mut();
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
}

fn text_response(status_code: StatusCode, body: &'static str) -> Response {
    let mut response = (status_code, body).into_response();
    page_headers(&mut response);
    response
}

fn redirect_response(location: &str) -> Result<Response, BusinessError> {
    let location = HeaderValue::from_str(location).map_err(|_| unavailable())?;
    let mut response = StatusCode::SEE_OTHER.into_response();
    response.headers_mut().insert(header::LOCATION, location);
    page_headers(&mut response);
    Ok(response)
}

/// The single usable Host value. A duplicate or non-UTF8 Host is a
/// guard failure (`None`), never an authority input: the TS guard is
/// total and runs before any session read.
fn single_host(headers: &HeaderMap) -> Option<String> {
    let mut values = headers.get_all(header::HOST).iter();
    let first = values.next()?.to_str().ok()?;
    if values.next().is_some() || first.is_empty() {
        return None;
    }
    Some(first.to_owned())
}

async fn continuation_page(
    State(state): State<Arc<ContinuationPageState>>,
    request: Request,
) -> Response {
    let (parts, _body) = request.into_parts();
    let path_and_query = parts
        .uri
        .path_and_query()
        .map(|value| value.as_str().to_owned())
        .unwrap_or_else(|| parts.uri.path().to_owned());
    let host = single_host(&parts.headers);
    // TS guard facts, collapsed to what a proxied native request can
    // prove: Host equals the configured account host, and an
    // absolute-form authority, when present, equals that Host. The
    // configured-origin presence and pathname clauses stay with the
    // decision owner; a gateway-proxied request carries no scheme,
    // so the TS `url.origin` equality is this Host equality.
    let account_guard_ok = host.as_deref() == Some(state.account_host.as_str())
        && parts.uri.authority().map_or(true, |authority| {
            host.as_deref() == Some(authority.as_str())
        });
    let outcome = legal_enrollment_continue_request(
        state.authority.as_ref(),
        state.handoff.as_ref(),
        state.recheck.as_ref(),
        ContinuationRequest {
            method: parts.method.as_str(),
            account_origin: Some(&state.account_origin),
            account_guard_ok,
            path_and_query: &path_and_query,
            headers: &parts.headers,
        },
    )
    .await;
    match outcome {
        Ok(ContinuationOutcome::Redirect(location))
        | Ok(ContinuationOutcome::LoginRedirect(location)) => redirect_response(&location)
            .unwrap_or_else(|error| {
                let mut response = error_response(error);
                page_headers(&mut response);
                response
            }),
        Ok(ContinuationOutcome::NotFound) => text_response(StatusCode::NOT_FOUND, "Not found"),
        Ok(ContinuationOutcome::MethodNotAllowed) => {
            let mut response = text_response(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed");
            response
                .headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static("GET"));
            response
        }
        Ok(ContinuationOutcome::InvalidReturn) => text_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Invalid invitation return",
        ),
        Err(error) => {
            let mut response = error_response(error);
            page_headers(&mut response);
            response
        }
    }
}

/// `GET /legal-portal/continue`: the account-host enrollment
/// continuation page ingress. Composition supplies the verified
/// central-account authority, the legal-portal handoff and the
/// existing enrollment recheck read; this router never resolves a
/// session or a product origin itself. A malformed configured origin
/// fails composition closed, like `enroll_router`.
pub fn continuation_page_router(
    config: ContinuationPageConfig,
    authority: Arc<dyn ContinuationAuthority>,
    handoff: Arc<dyn ContinuationHandoff>,
    recheck: Arc<dyn PortalEnrollmentRecheck>,
) -> Result<Router, BusinessError> {
    let account_origin = bare_origin(&config.account_origin).ok_or_else(config_invalid)?;
    let account_host = account_origin
        .split_once("://")
        .map(|(_, host)| host.to_owned())
        .filter(|host| !host.is_empty())
        .ok_or_else(config_invalid)?;
    Ok(Router::new()
        .route(CONTINUATION_PATH, routing::any(continuation_page))
        .with_state(Arc::new(ContinuationPageState {
            account_origin,
            account_host,
            authority,
            handoff,
            recheck,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_legal_portal::{PortalActor, PortalFuture};
    use crate::application::legal_enrollment_continuation::ContinuationVerified;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use erpx_platform_runtime_server::public::http_support::to_bytes;
    use tower::ServiceExt as _;

    const ORIGIN: &str = "https://account.example.test";
    const RETURN: &str = "/legal-portal/continue?holding=acme&share=share-1";
    const LOGIN: &str = "https://account.example.test/login?next=%2Flegal-portal%2Fcontinue%3Fholding%3Dacme%26share%3Dshare-1";
    const DESTINATION: &str = "https://legal.example.test/sso/start?next=%2Fpublic%2Flaunch%3Fnext%3D%252Flegal-portal%252Facme%253Fshare%253Dshare-1";

    #[derive(Clone, Copy, Default, PartialEq)]
    enum AuthorityResult {
        #[default]
        Ok,
        Unauth,
    }

    struct Authority {
        result: AuthorityResult,
    }

    impl ContinuationAuthority for Authority {
        fn verify<'a>(
            &'a self,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> PortalFuture<'a, ContinuationVerified> {
            let result = match self.result {
                AuthorityResult::Ok => Ok(ContinuationVerified {
                    actor: PortalActor {
                        user_id: "user-1".into(),
                        email: "reader@example.test".into(),
                        session_id: "session-1".into(),
                    },
                    context_key: "holding-1".into(),
                }),
                AuthorityResult::Unauth => Err(BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "The shared Legal sign-in is required.",
                )),
            };
            Box::pin(async move { result })
        }
    }

    struct Handoff {
        destination: Option<String>,
    }

    impl ContinuationHandoff for Handoff {
        fn handoff(&self, _launch_path: &str) -> Option<String> {
            self.destination.clone()
        }
    }

    struct Recheck {
        found: bool,
    }

    impl PortalEnrollmentRecheck for Recheck {
        fn recheck<'a>(
            &'a self,
            _actor: &'a PortalActor,
            _context_key: &'a str,
            _share_id: &'a str,
        ) -> PortalFuture<'a, Option<String>> {
            let result = Ok(self.found.then(|| "share-1".to_owned()));
            Box::pin(async move { result })
        }
    }

    fn page_router(authority: AuthorityResult, destination: Option<String>, found: bool) -> Router {
        continuation_page_router(
            ContinuationPageConfig {
                account_origin: ORIGIN.into(),
            },
            Arc::new(Authority { result: authority }),
            Arc::new(Handoff { destination }),
            Arc::new(Recheck { found }),
        )
        .unwrap()
    }

    fn page_request(method: &str, uri: &str, host: &str) -> Request {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, host)
            .body(Body::empty())
            .expect("request")
    }

    async fn body_text(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), 16_384).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    fn assert_page_headers(response: &Response) {
        let headers = response.headers();
        assert_eq!(
            headers.get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(headers.get("referrer-policy").unwrap(), "no-referrer");
        assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
    }

    #[tokio::test]
    async fn valid_share_is_empty_303_to_the_handoff() {
        let router = page_router(AuthorityResult::Ok, Some(DESTINATION.into()), true);
        let response = router
            .oneshot(page_request("GET", RETURN, "account.example.test"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response.headers().get(header::LOCATION).unwrap(),
            DESTINATION
        );
        assert_page_headers(&response);
        assert_eq!(body_text(response).await, "");
    }

    #[tokio::test]
    async fn missing_auth_is_empty_303_to_login() {
        let router = page_router(AuthorityResult::Unauth, None, true);
        let response = router
            .oneshot(page_request(
                "GET",
                "/legal-portal/continue?share=share-1&holding=acme",
                "account.example.test",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers().get(header::LOCATION).unwrap(), LOGIN);
        assert_page_headers(&response);
        assert_eq!(body_text(response).await, "");
    }

    #[tokio::test]
    async fn non_get_on_the_account_host_is_405_with_allow() {
        let router = page_router(AuthorityResult::Ok, Some(DESTINATION.into()), true);
        let response = router
            .oneshot(page_request("POST", RETURN, "account.example.test"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(response.headers().get(header::ALLOW).unwrap(), "GET");
        assert_page_headers(&response);
        assert_eq!(body_text(response).await, "Method not allowed");
    }

    #[tokio::test]
    async fn foreign_host_is_plain_404_even_for_post() {
        let router = page_router(AuthorityResult::Ok, Some(DESTINATION.into()), true);
        let response = router
            .oneshot(page_request("POST", RETURN, "evil.example.test"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_page_headers(&response);
        assert_eq!(body_text(response).await, "Not found");
    }

    #[tokio::test]
    async fn invalid_return_is_plain_422() {
        let router = page_router(AuthorityResult::Ok, Some(DESTINATION.into()), true);
        let response = router
            .oneshot(page_request(
                "GET",
                "/legal-portal/continue?holding=acme",
                "account.example.test",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_page_headers(&response);
        assert_eq!(body_text(response).await, "Invalid invitation return");
    }

    #[tokio::test]
    async fn revoked_share_is_the_json_404_with_page_headers() {
        let router = page_router(AuthorityResult::Ok, Some(DESTINATION.into()), false);
        let response = router
            .oneshot(page_request("GET", RETURN, "account.example.test"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_page_headers(&response);
        let body: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 16_384).await.unwrap()).unwrap();
        assert_eq!(body["error"]["code"], "LEGAL_SHARE_UNAVAILABLE");
        assert_eq!(
            body["error"]["message"],
            "This share expired or is unavailable."
        );
    }

    #[tokio::test]
    async fn duplicate_host_is_plain_404() {
        let router = page_router(AuthorityResult::Ok, Some(DESTINATION.into()), true);
        let request = Request::builder()
            .method("GET")
            .uri(RETURN)
            .header(header::HOST, "account.example.test")
            .header(header::HOST, "account.example.test")
            .body(Body::empty())
            .expect("request");
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(body_text(response).await, "Not found");
    }

    #[test]
    fn router_configuration_is_fail_closed() {
        let ports = || {
            (
                Arc::new(Authority {
                    result: AuthorityResult::Ok,
                }) as Arc<dyn ContinuationAuthority>,
                Arc::new(Handoff { destination: None }) as Arc<dyn ContinuationHandoff>,
                Arc::new(Recheck { found: true }) as Arc<dyn PortalEnrollmentRecheck>,
            )
        };
        for origin in [
            "",
            "https://",
            "account.example.test",
            "https://account.example.test/path",
        ] {
            let (authority, handoff, recheck) = ports();
            assert_eq!(
                continuation_page_router(
                    ContinuationPageConfig {
                        account_origin: origin.into(),
                    },
                    authority,
                    handoff,
                    recheck,
                )
                .unwrap_err()
                .code,
                "LEGAL_PORTAL_CONFIG_INVALID",
                "{origin:?}"
            );
        }
        let (authority, handoff, recheck) = ports();
        assert!(
            continuation_page_router(
                ContinuationPageConfig {
                    account_origin: ORIGIN.into(),
                },
                authority,
                handoff,
                recheck,
            )
            .is_ok()
        );
        // One optional trailing slash normalizes through `bare_origin`.
        let (authority, handoff, recheck) = ports();
        assert!(
            continuation_page_router(
                ContinuationPageConfig {
                    account_origin: format!("{ORIGIN}/"),
                },
                authority,
                handoff,
                recheck,
            )
            .is_ok()
        );
    }
}
