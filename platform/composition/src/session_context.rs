//! Composition for the loopback session-context bridge.
//!
//! The dev gateway calls `GET /internal/session-context` with the browser's
//! cookies and then injects the six returned private context headers into the
//! proxied native request. Account proof, selected work role and the Holding
//! unit are resolved here; the owner crates keep their authority and SQL.
use crate::business_http::BusinessScopeSlugs;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience, SystemAccountClock,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::HoldingWorkSourcePreparation,
    native_lane_44::{
        ActiveWorkFn, ActiveWorkRoleView, RouteFuture, SessionContextTarget, WorkScopeLease,
        session_context_router,
    },
    work_context::{HoldingWorkContextInspector, HoldingWorkspaceRequest},
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router, header};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind};
use sqlx::PgConnection;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone)]
struct SessionSources;

impl HoldingWorkSourcePreparation for SessionSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_ACCESS_UNAVAILABLE",
        "Unable to read current account access.",
    )
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

fn require_active(proof: &DeviceProof) -> Result<(), BusinessError> {
    if proof.active.is_none() {
        return Err(unauthenticated());
    }
    Ok(())
}

async fn verify_session(
    entry: &Entry,
    host: &str,
    proof: DeviceProof,
) -> Result<(), BusinessError> {
    entry
        .inspector
        .with_holding_account(host, proof, SessionSources, |_, _| {
            Box::pin(async { Ok(()) })
        })
        .await
        .map_err(business)
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before retrying.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

struct Entry {
    holding_id: String,
    inspector: Arc<HoldingWorkContextInspector>,
}

pub struct SessionContextLease {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    entries: BTreeMap<String, Entry>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl SessionContextLease {
    fn company(&self, headers: &HeaderMap, holding_id: &str) -> Option<CompanyId> {
        match unique_request_header(headers, "x-erpx-requested-company") {
            Ok(Some(requested)) => return CompanyId::new(requested).ok(),
            Ok(None) => {}
            Err(_) => return None,
        }
        let cookie = format!("erpx_company_{holding_id}=");
        let mut distinct: Vec<&str> = Vec::new();
        for value in headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(';'))
            .map(str::trim)
            .filter_map(|pair| pair.strip_prefix(cookie.as_str()))
            .filter(|value| !value.is_empty())
        {
            if !distinct.contains(&value) {
                distinct.push(value);
            }
        }
        match distinct.as_slice() {
            [only] => CompanyId::new(*only).ok(),
            _ => None,
        }
    }
}

impl WorkScopeLease for SessionContextLease {
    fn load_active_roles(
        &self,
        host: &str,
        headers: &HeaderMap,
        work: ActiveWorkFn,
    ) -> RouteFuture<'_, ActiveWorkRoleView> {
        let entry = self.entries.get(host);
        let policy = self.policy.clone();
        let scopes = self.scopes.clone();
        let host = host.to_owned();
        let headers = headers.clone();
        Box::pin(async move {
            let entry = entry.ok_or_else(|| {
                BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
            })?;
            let inbound = parse_inbound_account_request(&policy, &headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."));
            }
            let proof = inbound.into_proof();
            require_active(&proof)?;
            let company = match self.company(&headers, &entry.holding_id) {
                Some(company) => company,
                None => {
                    // No company signal: verify the session before answering
                    // 409, so a presented-but-invalid proof still sees 401.
                    // An authenticated caller keeps WORK_CONTEXT_CHANGED.
                    verify_session(entry, &host, proof).await?;
                    return Err(changed());
                }
            };
            let (branch, department) = match scopes.slugs(&headers) {
                Ok(slugs) => slugs,
                Err(error) => {
                    verify_session(entry, &host, proof).await?;
                    return Err(error);
                }
            };
            let request = HoldingWorkspaceRequest {
                company_id: company,
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            };
            let clock = self.clock.clone();
            entry
                .inspector
                .with_account_work(&host, proof, request, SessionSources, move |c, scope| {
                    let work = work.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        scope.require_current(c, clock.now().get()).await?;
                        let view =
                            work(c, scope).await.map_err(PgTransactionError::Business)?;
                        scope.require_current(c, clock.now().get()).await?;
                        Ok(view)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

/// Build the loopback context router from exact Holding entries. Each entry is
/// `(host, holding_slug, holding_id, inspector)`; the host must be unique.
pub fn session_context_lease_for_holdings(
    entries: Vec<(
        String,
        String,
        String,
        Arc<HoldingWorkContextInspector>,
    )>,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
) -> Result<Arc<dyn WorkScopeLease>, BusinessError> {
    build_lease(entries, policy, scopes, Arc::new(SystemAccountClock))
}

fn build_lease(
    entries: Vec<(
        String,
        String,
        String,
        Arc<HoldingWorkContextInspector>,
    )>,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<Arc<dyn WorkScopeLease>, BusinessError> {
    let mut lease = BTreeMap::new();
    for (host, _, holding_id, inspector) in entries {
        if lease
            .insert(
                host,
                Entry {
                    holding_id,
                    inspector,
                },
            )
            .is_some()
        {
            return Err(BusinessError::invalid(
                "SESSION_CONTEXT_CONFIG_INVALID",
                "Use exact distinct loopback Holding targets.",
            ));
        }
    }
    Ok(Arc::new(SessionContextLease {
        policy,
        scopes,
        entries: lease,
        clock,
    }))
}

pub fn session_context_router_for_holdings(
    entries: Vec<(
        String,
        String,
        String,
        Arc<HoldingWorkContextInspector>,
    )>,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    clock: Arc<dyn Clock + Send + Sync>,
) -> Result<Router, BusinessError> {
    let targets = entries
        .iter()
        .map(|(host, holding_slug, holding_id, _)| SessionContextTarget {
            host: host.clone(),
            holding_slug: holding_slug.clone(),
            holding_id: holding_id.clone(),
        })
        .collect();
    let lease = build_lease(entries, policy, scopes, clock.clone())?;
    session_context_router(targets, lease, clock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::{HoldingOrigin, SecretDigest};
    use erpx_platform_runtime_server::public::http_support::HeaderValue;
    use erpx_platform_shared_server::public::TimestampMillis;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FixedClock;

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(9_000)
        }
    }

    struct NoScopes;

    impl BusinessScopeSlugs for NoScopes {
        fn slugs(
            &self,
            _headers: &HeaderMap,
        ) -> Result<(Option<String>, Option<String>), BusinessError> {
            Ok((None, None))
        }
    }

    fn lease() -> SessionContextLease {
        SessionContextLease {
            policy: Arc::new(AccountPolicy {
                account_origin: "https://account.example.test".into(),
                account_host: "account.example.test".into(),
                environment: "development".into(),
                require_email_verification: false,
                holdings: vec![HoldingOrigin {
                    origin: "https://acme.example.test".into(),
                    host: "acme.example.test".into(),
                    audience: "holding:development:h001:acme.example.test".into(),
                }],
                products: Vec::new(),
            }),
            scopes: Arc::new(NoScopes),
            entries: BTreeMap::new(),
            clock: Arc::new(FixedClock),
        }
    }

    fn cookie_headers(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_str(value).unwrap());
        headers
    }

    #[test]
    fn missing_active_proof_fails_closed() {
        let error = require_active(&DeviceProof::default()).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "UNAUTHENTICATED");
    }

    #[test]
    fn present_active_proof_passes_gate() {
        let digest = SecretDigest::new("a".repeat(64)).unwrap();
        let proof = DeviceProof {
            browser: None,
            active: Some(digest),
            saved: Vec::new(),
        };
        assert!(require_active(&proof).is_ok());
    }

    #[test]
    fn company_cookie_resolution_is_exact_and_absent_without_signal() {
        let lease = lease();
        let headers = cookie_headers("erpx_company_h001=co-1; other=x");
        let company = lease.company(&headers, "h001").unwrap();
        assert_eq!(company.as_str(), "co-1");
        assert!(lease.company(&HeaderMap::new(), "h001").is_none());
        assert!(lease.company(&headers, "h999").is_none());
    }

    fn requested_headers(requested: &str, cookie: &str) -> HeaderMap {
        let mut headers = cookie_headers(cookie);
        headers.insert(
            "x-erpx-requested-company",
            HeaderValue::from_str(requested).unwrap(),
        );
        headers
    }

    #[test]
    fn requested_company_beats_cookie() {
        let lease = lease();
        let headers = requested_headers("co-requested", "erpx_company_h001=co-cookie");
        assert_eq!(
            lease.company(&headers, "h001").unwrap().as_str(),
            "co-requested"
        );
    }

    #[test]
    fn invalid_requested_company_never_falls_back_to_cookie() {
        let lease = lease();
        let headers = requested_headers("", "erpx_company_h001=co-cookie");
        assert!(lease.company(&headers, "h001").is_none());
    }

    #[test]
    fn duplicate_requested_company_headers_resolve_to_no_company() {
        let lease = lease();
        let mut headers = requested_headers("co-1", "erpx_company_h001=co-cookie");
        headers.append(
            "x-erpx-requested-company",
            HeaderValue::from_str("co-1").unwrap(),
        );
        assert!(lease.company(&headers, "h001").is_none());
    }

    #[test]
    fn duplicate_distinct_cookies_resolve_to_no_company() {
        let lease = lease();
        let headers = cookie_headers("erpx_company_h001=co-1; erpx_company_h001=co-2");
        assert!(lease.company(&headers, "h001").is_none());
    }

    #[test]
    fn duplicate_identical_cookies_and_empty_first_resolve_the_value() {
        let lease = lease();
        let same = cookie_headers("erpx_company_h001=co-1; erpx_company_h001=co-1");
        assert_eq!(lease.company(&same, "h001").unwrap().as_str(), "co-1");
        let empty_first = cookie_headers("erpx_company_h001=; erpx_company_h001=co-1");
        assert_eq!(
            lease.company(&empty_first, "h001").unwrap().as_str(),
            "co-1"
        );
    }

    #[tokio::test]
    async fn unknown_host_never_invokes_work() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let work: ActiveWorkFn = Arc::new(move |_, _| {
            counter.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                Ok(ActiveWorkRoleView {
                    company_id: "co-1".into(),
                    user_id: "user-1".into(),
                    options: Vec::new(),
                    selection: None,
                })
            })
        });
        let lease = lease();
        let error = lease
            .load_active_roles("unknown.example.test", &HeaderMap::new(), work)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}
