//! Decision logic for `GET /legal-portal/continue` on the account host.
//!
//! SQL-free mirror of the retired TS page
//! (`adapters/enrollment-continuation.ts:19-32`): account guard, then
//! method, then the closed return path, then the verified-actor
//! recheck, then the tenant launch handoff. This navigation neither
//! accepts an invitation nor records consent. Composition supplies the
//! verified central account (`ContinuationAuthority`, the retired
//! `portalContext`), the recheck read (`PortalEnrollmentRecheck`, the
//! existing `PgPortalEnrollmentRecheck` port) and the legal-portal
//! handoff (`configuredProductHandoff('legal-portal', ..)`); the HTTP
//! shell that maps outcomes to statuses stays with composition.

use crate::adapters::native_r3_legal_portal::{PortalActor, PortalFuture};
use crate::domain::legal_enrollment_continuation::{
    CONTINUATION_PATH, launch_path, login_url, parse_return, portal_continue_target,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PORTAL_UNAVAILABLE",
        "The native Legal portal is unavailable.",
    )
}

fn is_unauthenticated(error: &BusinessError) -> bool {
    error.kind == FailureKind::Unauthenticated
}

/// Recheck port for `legalEnrollmentContinuation`: returns the source
/// share id when the verified actor still owns the retained share.
pub trait PortalEnrollmentRecheck: Send + Sync {
    fn recheck<'a>(
        &'a self,
        actor: &'a PortalActor,
        context_key: &'a str,
        share_id: &'a str,
    ) -> PortalFuture<'a, Option<String>>;
}

/// The verified central account plus the Holding pool key it resolved
/// to, exactly what the retired `portalContext(holdingSlug)` returned
/// (`actor` and the `holdingResources(binding.id)` dispatch). The
/// composition adapter checks the session before the binding, so a
/// missing session wins over an unknown Holding, like the TS page.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContinuationVerified {
    pub actor: PortalActor,
    pub context_key: String,
}

/// Session and Holding-binding verification. Any missing-session
/// failure must carry `FailureKind::Unauthenticated` (the native form
/// of the TS `UNAUTHENTICATED` / 401 catch); every other failure
/// propagates to the caller unchanged.
pub trait ContinuationAuthority: Send + Sync {
    fn verify<'a>(
        &'a self,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> PortalFuture<'a, ContinuationVerified>;
}

/// `configuredProductHandoff('legal-portal', launch_path)`: the
/// absolute SSO entry on the legal-portal product origin, or `None`
/// when no handoff is configured (the TS page answers 404).
pub trait ContinuationHandoff: Send + Sync {
    fn handoff(&self, launch_path: &str) -> Option<String>;
}

/// One continuation request, transport facts only. `account_guard_ok`
/// is every TS guard clause except configured-origin presence and the
/// pathname, which this owner rechecks itself so the 404-before-405
/// order cannot drift: `productHostForHost(host) == 'account'`, the
/// request URL origin equals the configured account origin, and the
/// Host header equals the request URL host. `path_and_query` is the
/// URL pathname plus search (never a fragment).
pub struct ContinuationRequest<'a> {
    pub method: &'a str,
    pub account_origin: Option<&'a str>,
    pub account_guard_ok: bool,
    pub path_and_query: &'a str,
    pub headers: &'a HeaderMap,
}

/// The page outcome before HTTP mapping: two 303 redirects, the three
/// plain-text refusals, or a propagated `BusinessError` (expired share
/// included) that the HTTP shell renders like the TS `errorResponse`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ContinuationOutcome {
    /// 303 to the legal-portal handoff destination.
    Redirect(String),
    /// 303 to the account `/login?next=<continuation>` recovery.
    LoginRedirect(String),
    /// 404 `Not found` (guard failure, unlaunchable target, no handoff).
    NotFound,
    /// 405 `Method not allowed` with `Allow: GET`.
    MethodNotAllowed,
    /// 422 `Invalid invitation return`.
    InvalidReturn,
}

fn login_redirect(origin: &str, continuation: &str) -> Result<ContinuationOutcome, BusinessError> {
    login_url(origin, continuation)
        .map(ContinuationOutcome::LoginRedirect)
        .ok_or_else(unavailable)
}

fn pathname_of(path_and_query: &str) -> &str {
    path_and_query.split(['?', '#']).next().unwrap_or_default()
}

/// `legalEnrollmentContinueRequest` without its HTTP shell, in the
/// TS order: guard 404, method 405, return path 422, verify, recheck,
/// launch, handoff. An unauthenticated failure from verification or
/// the recheck becomes the login redirect (the TS catch covers both);
/// an expired or revoked share propagates as the retired 404
/// `LEGAL_SHARE_UNAVAILABLE` when the recheck finds no retained share.
pub async fn legal_enrollment_continue_request<
    A: ContinuationAuthority + ?Sized,
    H: ContinuationHandoff + ?Sized,
    S: PortalEnrollmentRecheck + ?Sized,
>(
    authority: &A,
    handoff: &H,
    recheck: &S,
    request: ContinuationRequest<'_>,
) -> Result<ContinuationOutcome, BusinessError> {
    let Some(account_origin) = request.account_origin.filter(|origin| !origin.is_empty()) else {
        return Ok(ContinuationOutcome::NotFound);
    };
    if !request.account_guard_ok || pathname_of(request.path_and_query) != CONTINUATION_PATH {
        return Ok(ContinuationOutcome::NotFound);
    }
    if request.method != "GET" {
        return Ok(ContinuationOutcome::MethodNotAllowed);
    }
    let Some(parsed) = parse_return(request.path_and_query) else {
        return Ok(ContinuationOutcome::InvalidReturn);
    };
    let verified = match authority.verify(&parsed.holding, request.headers).await {
        Ok(verified) => verified,
        Err(error) if is_unauthenticated(&error) => {
            return login_redirect(account_origin, &parsed.continuation);
        }
        Err(error) => return Err(error),
    };
    if verified.actor.user_id.is_empty()
        || verified.actor.email.is_empty()
        || verified.actor.session_id.is_empty()
        || verified.context_key.is_empty()
    {
        return Err(unavailable());
    }
    let target = match recheck
        .recheck(&verified.actor, &verified.context_key, &parsed.share)
        .await
    {
        Ok(Some(source_id)) => portal_continue_target(&parsed.holding, &source_id),
        Ok(None) => {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "LEGAL_SHARE_UNAVAILABLE",
                "This share expired or is unavailable.",
            ));
        }
        Err(error) if is_unauthenticated(&error) => {
            return login_redirect(account_origin, &parsed.continuation);
        }
        Err(error) => return Err(error),
    };
    let Some(launch) = launch_path(&target) else {
        return Ok(ContinuationOutcome::NotFound);
    };
    // The TS `destination` is falsy for an empty handoff result; a
    // control character can never be a safe `Location`, so both are
    // the same 404 instead of a broken redirect.
    match handoff.handoff(&launch) {
        Some(destination)
            if !destination.is_empty()
                && !destination
                    .chars()
                    .any(|c| (c as u32) < 0x20 || (c as u32) == 0x7f) =>
        {
            Ok(ContinuationOutcome::Redirect(destination))
        }
        _ => Ok(ContinuationOutcome::NotFound),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use std::sync::Mutex;

    const ORIGIN: &str = "https://account.example.test";
    const RETURN: &str = "/legal-portal/continue?holding=acme&share=share-1";
    const LOGIN: &str = "https://account.example.test/login?next=%2Flegal-portal%2Fcontinue%3Fholding%3Dacme%26share%3Dshare-1";
    const LAUNCH: &str = "/public/launch?next=%2Flegal-portal%2Facme%3Fshare%3Dshare-1";
    const DESTINATION: &str = "https://legal.example.test/sso/start?next=%2Fpublic%2Flaunch%3Fnext%3D%252Flegal-portal%252Facme%253Fshare%253Dshare-1";

    fn unauthenticated() -> BusinessError {
        BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "The shared Legal sign-in is required.",
        )
    }

    fn down() -> BusinessError {
        BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_PORTAL_READ_UNAVAILABLE",
            "The shared Legal collection could not be read.",
        )
    }

    #[derive(Clone, Copy, Default, PartialEq)]
    enum AuthorityResult {
        #[default]
        Ok,
        Unauth,
        Down,
        EmptyContext,
    }

    #[derive(Default)]
    struct Authority {
        calls: Mutex<Vec<String>>,
        result: AuthorityResult,
    }

    impl Authority {
        fn ok() -> Self {
            Self::default()
        }
        fn failing(result: AuthorityResult) -> Self {
            Self {
                result,
                ..Self::default()
            }
        }
    }

    impl ContinuationAuthority for Authority {
        fn verify<'a>(
            &'a self,
            holding_slug: &'a str,
            _: &'a HeaderMap,
        ) -> PortalFuture<'a, ContinuationVerified> {
            self.calls.lock().unwrap().push(holding_slug.to_owned());
            let result = match self.result {
                AuthorityResult::Ok => Ok(ContinuationVerified {
                    actor: PortalActor {
                        user_id: "user-1".into(),
                        email: "reader@example.test".into(),
                        session_id: "session-1".into(),
                    },
                    context_key: "holding-1".into(),
                }),
                AuthorityResult::Unauth => Err(unauthenticated()),
                AuthorityResult::Down => Err(down()),
                AuthorityResult::EmptyContext => Ok(ContinuationVerified {
                    actor: PortalActor {
                        user_id: "user-1".into(),
                        email: "reader@example.test".into(),
                        session_id: "session-1".into(),
                    },
                    context_key: String::new(),
                }),
            };
            Box::pin(async move { result })
        }
    }

    #[derive(Default)]
    struct Handoff {
        calls: Mutex<Vec<String>>,
        destination: Option<String>,
    }

    impl ContinuationHandoff for Handoff {
        fn handoff(&self, launch_path: &str) -> Option<String> {
            self.calls.lock().unwrap().push(launch_path.to_owned());
            self.destination.clone()
        }
    }

    #[derive(Clone, Copy, Default, PartialEq)]
    enum RecheckResult {
        #[default]
        Found,
        Missing,
        Unauth,
        Down,
    }

    #[derive(Default)]
    struct Recheck {
        calls: Mutex<Vec<(String, String, String, String)>>,
        result: RecheckResult,
    }

    impl Recheck {
        fn found() -> Self {
            Self::default()
        }
        fn failing(result: RecheckResult) -> Self {
            Self {
                result,
                ..Self::default()
            }
        }
    }

    impl PortalEnrollmentRecheck for Recheck {
        fn recheck<'a>(
            &'a self,
            actor: &'a PortalActor,
            context_key: &'a str,
            share_id: &'a str,
        ) -> PortalFuture<'a, Option<String>> {
            self.calls.lock().unwrap().push((
                actor.user_id.clone(),
                context_key.to_owned(),
                share_id.to_owned(),
                actor.email.clone(),
            ));
            let result = match self.result {
                RecheckResult::Found => Ok(Some("share-1".into())),
                RecheckResult::Missing => Ok(None),
                RecheckResult::Unauth => Err(unauthenticated()),
                RecheckResult::Down => Err(down()),
            };
            Box::pin(async move { result })
        }
    }

    fn request<'a>(headers: &'a HeaderMap, path_and_query: &'a str) -> ContinuationRequest<'a> {
        ContinuationRequest {
            method: "GET",
            account_origin: Some(ORIGIN),
            account_guard_ok: true,
            path_and_query,
            headers,
        }
    }

    #[tokio::test]
    async fn valid_share_redirects_through_the_launch_handoff() {
        let headers = HeaderMap::new();
        let authority = Authority::ok();
        let handoff = Handoff {
            destination: Some(DESTINATION.into()),
            ..Handoff::default()
        };
        let recheck = Recheck::found();
        let outcome = legal_enrollment_continue_request(
            &authority,
            &handoff,
            &recheck,
            request(&headers, RETURN),
        )
        .await
        .unwrap();
        assert_eq!(outcome, ContinuationOutcome::Redirect(DESTINATION.into()));
        assert_eq!(*authority.calls.lock().unwrap(), vec!["acme".to_owned()]);
        assert_eq!(
            *recheck.calls.lock().unwrap(),
            vec![(
                "user-1".to_owned(),
                "holding-1".to_owned(),
                "share-1".to_owned(),
                "reader@example.test".to_owned()
            )]
        );
        assert_eq!(*handoff.calls.lock().unwrap(), vec![LAUNCH.to_owned()]);
    }

    #[tokio::test]
    async fn missing_auth_redirects_to_login_without_rechecking() {
        let headers = HeaderMap::new();
        let authority = Authority::failing(AuthorityResult::Unauth);
        let handoff = Handoff::default();
        let recheck = Recheck::found();
        // Reversed query order still normalizes into `next`.
        let outcome = legal_enrollment_continue_request(
            &authority,
            &handoff,
            &recheck,
            request(
                &headers,
                "/legal-portal/continue?share=share-1&holding=acme",
            ),
        )
        .await
        .unwrap();
        assert_eq!(outcome, ContinuationOutcome::LoginRedirect(LOGIN.into()));
        assert!(recheck.calls.lock().unwrap().is_empty());
        assert!(handoff.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn expired_share_propagates_the_retired_404() {
        let headers = HeaderMap::new();
        let authority = Authority::ok();
        let handoff = Handoff::default();
        let recheck = Recheck::failing(RecheckResult::Missing);
        let error = legal_enrollment_continue_request(
            &authority,
            &handoff,
            &recheck,
            request(&headers, RETURN),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEGAL_SHARE_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.message, "This share expired or is unavailable.");
        assert!(handoff.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn bad_target_and_missing_handoff_are_not_found_without_a_redirect() {
        let headers = HeaderMap::new();
        // Reserved slug: the recheck target cannot launch, so the
        // handoff port is never consulted (TS falsy-destination 404).
        let authority = Authority::ok();
        let handoff = Handoff {
            destination: Some(DESTINATION.into()),
            ..Handoff::default()
        };
        let recheck = Recheck::found();
        let outcome = legal_enrollment_continue_request(
            &authority,
            &handoff,
            &recheck,
            request(
                &headers,
                "/legal-portal/continue?holding=enroll&share=share-1",
            ),
        )
        .await
        .unwrap();
        assert_eq!(outcome, ContinuationOutcome::NotFound);
        assert!(handoff.calls.lock().unwrap().is_empty());
        // Valid share, but no handoff configured.
        let handoff = Handoff::default();
        let outcome = legal_enrollment_continue_request(
            &Authority::ok(),
            &handoff,
            &Recheck::found(),
            request(&headers, RETURN),
        )
        .await
        .unwrap();
        assert_eq!(outcome, ContinuationOutcome::NotFound);
        assert_eq!(*handoff.calls.lock().unwrap(), vec![LAUNCH.to_owned()]);
    }

    #[tokio::test]
    async fn guard_method_and_return_order_match_the_ts_page() {
        let headers = HeaderMap::new();
        let authority = Authority::ok();
        let handoff = Handoff::default();
        let recheck = Recheck::found();
        // No configured account origin: 404 before anything runs.
        let mut req = request(&headers, RETURN);
        req.account_origin = None;
        assert_eq!(
            legal_enrollment_continue_request(&authority, &handoff, &recheck, req)
                .await
                .unwrap(),
            ContinuationOutcome::NotFound
        );
        // Foreign host or wrong pathname: 404, even for POST.
        let mut req = request(
            &headers,
            "/legal-portal/continues?holding=acme&share=share-1",
        );
        req.method = "POST";
        assert_eq!(
            legal_enrollment_continue_request(&authority, &handoff, &recheck, req)
                .await
                .unwrap(),
            ContinuationOutcome::NotFound
        );
        let mut req = request(&headers, RETURN);
        req.account_guard_ok = false;
        assert_eq!(
            legal_enrollment_continue_request(&authority, &handoff, &recheck, req)
                .await
                .unwrap(),
            ContinuationOutcome::NotFound
        );
        // Right page, wrong method: 405 before return validation.
        let mut req = request(&headers, "/legal-portal/continue");
        req.method = "POST";
        assert_eq!(
            legal_enrollment_continue_request(&authority, &handoff, &recheck, req)
                .await
                .unwrap(),
            ContinuationOutcome::MethodNotAllowed
        );
        // Right page and method, closed return violated: 422.
        for path in [
            "/legal-portal/continue",
            "/legal-portal/continue?holding=acme&share=a&share=b",
            "/legal-portal/continue?holding=acme&share=a&token=secret",
        ] {
            assert_eq!(
                legal_enrollment_continue_request(
                    &authority,
                    &handoff,
                    &recheck,
                    request(&headers, path),
                )
                .await
                .unwrap(),
                ContinuationOutcome::InvalidReturn,
                "{path}"
            );
        }
        assert!(authority.calls.lock().unwrap().is_empty());
        assert!(recheck.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn non_auth_failures_propagate_and_empty_facts_fail_closed() {
        let headers = HeaderMap::new();
        let handoff = Handoff::default();
        let error = legal_enrollment_continue_request(
            &Authority::failing(AuthorityResult::Down),
            &handoff,
            &Recheck::found(),
            request(&headers, RETURN),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEGAL_PORTAL_READ_UNAVAILABLE");
        let error = legal_enrollment_continue_request(
            &Authority::failing(AuthorityResult::EmptyContext),
            &handoff,
            &Recheck::found(),
            request(&headers, RETURN),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEGAL_PORTAL_UNAVAILABLE");
        let error = legal_enrollment_continue_request(
            &Authority::ok(),
            &handoff,
            &Recheck::failing(RecheckResult::Down),
            request(&headers, RETURN),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "LEGAL_PORTAL_READ_UNAVAILABLE");
        // A recheck-side unauthenticated failure is the TS catch too.
        let outcome = legal_enrollment_continue_request(
            &Authority::ok(),
            &handoff,
            &Recheck::failing(RecheckResult::Unauth),
            request(&headers, RETURN),
        )
        .await
        .unwrap();
        assert_eq!(outcome, ContinuationOutcome::LoginRedirect(LOGIN.into()));
    }
}
