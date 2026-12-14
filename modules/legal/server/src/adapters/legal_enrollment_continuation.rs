//! Backend adapters for the enrollment continuation decision.
//!
//! The recheck read itself is not duplicated here: composition hands
//! the existing `PgPortalEnrollmentRecheck` straight to the use case as
//! the `PortalEnrollmentRecheck` port. This file only bridges the
//! verified-actor and handoff facts: the native portal authority behind
//! the continuation authority port, and the two
//! `configuredProductHandoff('legal-portal', ..)` shapes (absolute SSO
//! entry on a configured product origin, or the bare launch path the
//! holding-routed fallback returns when no holding UI URL maps). The
//! holding-routing origin mapping itself is runtime configuration and
//! stays a composition-supplied `ContinuationHandoff`.

use crate::adapters::native_r3_legal_portal::{PortalAuthority, PortalFuture, PortalVerifyRequest};
use crate::application::legal_enrollment_continuation::{
    ContinuationAuthority, ContinuationHandoff, ContinuationVerified,
};
use crate::domain::legal_enrollment_continuation::{bare_origin, form_encode, safe_path};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

fn config_invalid() -> BusinessError {
    BusinessError::invalid(
        "LEGAL_PORTAL_CONFIG_INVALID",
        "Use an exact configured account host.",
    )
}

/// The native portal authority behind the continuation port: the inner
/// authority verifies the central session from the request headers and
/// resolves the Holding binding for the slug, exactly like the retired
/// `portalContext`. The one fixed account host is supplied at mount
/// time because the account page has no per-Holding target table; a
/// composition authority that instead resolves session plus binding
/// directly can implement `ContinuationAuthority` without this wrapper.
pub struct PortalContinuationAuthority {
    inner: Arc<dyn PortalAuthority>,
    account_host: String,
}

impl PortalContinuationAuthority {
    pub fn new(
        inner: Arc<dyn PortalAuthority>,
        account_host: String,
    ) -> Result<Self, BusinessError> {
        if account_host.is_empty()
            || account_host
                .chars()
                .any(|c| c.is_whitespace() || (c as u32) < 0x20 || (c as u32) == 0x7f)
        {
            return Err(config_invalid());
        }
        Ok(Self {
            inner,
            account_host,
        })
    }
}

impl ContinuationAuthority for PortalContinuationAuthority {
    fn verify<'a>(
        &'a self,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> PortalFuture<'a, ContinuationVerified> {
        Box::pin(async move {
            let verified = self
                .inner
                .verify(PortalVerifyRequest {
                    host: &self.account_host,
                    holding_slug,
                    headers,
                })
                .await?;
            Ok(ContinuationVerified {
                actor: verified.actor,
                context_key: verified.context_key,
            })
        })
    }
}

/// The non-holding-routing handoff branch: `/sso/start?next=<safed
/// launch>` on the configured legal-portal product origin, or `None`
/// when no origin is configured. A missing or malformed origin is
/// stored as `None`, never guessed.
pub struct ProductOriginHandoff {
    origin: Option<String>,
}

impl ProductOriginHandoff {
    pub fn new(origin: Option<String>) -> Self {
        Self {
            origin: origin.and_then(|origin| bare_origin(&origin)),
        }
    }
}

impl ContinuationHandoff for ProductOriginHandoff {
    fn handoff(&self, launch_path: &str) -> Option<String> {
        let origin = self.origin.as_ref()?;
        let target = safe_path(launch_path);
        Some(format!("{origin}/sso/start?next={}", form_encode(&target)))
    }
}

/// The holding-routed fallback: with holding routing enabled and no
/// mapped holding UI URL, `configuredProductHandoff` returns the
/// launch path itself. Composition selects this only for that branch.
pub struct LaunchPathHandoff;

impl ContinuationHandoff for LaunchPathHandoff {
    fn handoff(&self, launch_path: &str) -> Option<String> {
        (!launch_path.is_empty()).then(|| launch_path.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_legal_portal::{PortalActor, PortalVerified};
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::Mutex;

    #[derive(Clone, Copy, PartialEq)]
    enum AuthorityResult {
        Ok,
        Unauth,
    }

    struct Authority {
        calls: Mutex<Vec<(String, String)>>,
        result: AuthorityResult,
    }

    impl PortalAuthority for Authority {
        fn verify<'a>(
            &'a self,
            request: PortalVerifyRequest<'a>,
        ) -> PortalFuture<'a, PortalVerified> {
            self.calls
                .lock()
                .unwrap()
                .push((request.host.to_owned(), request.holding_slug.to_owned()));
            let result = match self.result {
                AuthorityResult::Ok => Ok(PortalVerified {
                    actor: PortalActor {
                        user_id: "user-1".into(),
                        email: "reader@example.test".into(),
                        session_id: "session-1".into(),
                    },
                    context_key: "holding-1".into(),
                    audience: Some("account".into()),
                    environment: Some("development".into()),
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

    #[tokio::test]
    async fn authority_adapter_verifies_on_the_account_host() {
        let inner = Arc::new(Authority {
            calls: Mutex::new(Vec::new()),
            result: AuthorityResult::Ok,
        });
        let adapter =
            PortalContinuationAuthority::new(inner.clone(), "account.example.test".into()).unwrap();
        let headers = HeaderMap::new();
        let verified = adapter.verify("acme", &headers).await.unwrap();
        assert_eq!(verified.context_key, "holding-1");
        assert_eq!(verified.actor.email, "reader@example.test");
        assert_eq!(
            *inner.calls.lock().unwrap(),
            vec![("account.example.test".to_owned(), "acme".to_owned())]
        );
        let denied = PortalContinuationAuthority::new(
            Arc::new(Authority {
                calls: Mutex::new(Vec::new()),
                result: AuthorityResult::Unauth,
            }),
            "account.example.test".into(),
        )
        .unwrap();
        let error = denied.verify("acme", &headers).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "UNAUTHENTICATED");
    }

    #[test]
    fn authority_adapter_rejects_a_blank_account_host() {
        let inner: Arc<dyn PortalAuthority> = Arc::new(Authority {
            calls: Mutex::new(Vec::new()),
            result: AuthorityResult::Ok,
        });
        for host in ["", " ", "account .test"] {
            let error = PortalContinuationAuthority::new(inner.clone(), host.into())
                .err()
                .expect("invalid host");
            assert_eq!(error.code, "LEGAL_PORTAL_CONFIG_INVALID", "{host:?}");
        }
    }

    #[test]
    fn product_origin_handoff_builds_the_sso_entry_or_none() {
        let launch = "/public/launch?next=%2Flegal-portal%2Facme%3Fshare%3Dshare-1";
        let handoff = ProductOriginHandoff::new(Some("https://legal.example.test".into()));
        assert_eq!(
            handoff.handoff(launch).as_deref(),
            Some(
                "https://legal.example.test/sso/start?next=%2Fpublic%2Flaunch%3Fnext%3D%252Flegal-portal%252Facme%253Fshare%253Dshare-1"
            )
        );
        // The blocked-path safing still mirrors the TS branch (`next=%2F`).
        assert_eq!(
            handoff.handoff("/login").as_deref(),
            Some("https://legal.example.test/sso/start?next=%2F")
        );
        for origin in [None, Some(String::new()), Some("not a url".into())] {
            assert_eq!(ProductOriginHandoff::new(origin).handoff(launch), None);
        }
        assert_eq!(
            ProductOriginHandoff::new(Some("https://legal.example.test/".into())).handoff(launch),
            handoff.handoff(launch)
        );
    }

    #[test]
    fn launch_path_handoff_returns_the_launch_unchanged() {
        assert_eq!(
            LaunchPathHandoff.handoff("/public/launch?next=%2Flegal-portal%2Facme"),
            Some("/public/launch?next=%2Flegal-portal%2Facme".into())
        );
        assert_eq!(LaunchPathHandoff.handoff(""), None);
    }
}
