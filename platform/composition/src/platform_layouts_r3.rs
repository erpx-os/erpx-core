//! Self-contained L05 Platform page-layout composition slice.
//!
//! The owner crate owns the exact `page_layouts` SELECT, the `{data}`
//! envelope and the security headers; this module only binds the two exact
//! Platform hosts and the Control pool. Authority facts are the Rust
//! equivalents of the retained `requireManageErpxContext()` gate plus
//! `workLayoutAuthorityFacts()`: the current session user, the selected
//! Platform role/assignment and that role's widget allow-list. They are
//! resolved by the already assembled manage-Erpx/work-layout authority and
//! registered here through [`register_platform_layout_authority`]. Without a
//! registration every read fails closed; no session, role or widget is minted
//! here, no TypeScript is called and no SQL is duplicated.
//!
//! Lead integration lines:
//!
//! `#[cfg(feature = "private-field-api")] pub mod platform_layouts_r3;` in lib.rs.
//! `router = crate::platform_layouts_r3::mount(router, config, pools)?;` in
//! `holding_route_mounts::mount`, and register the assembled authority before it.

use crate::private_development_api::DevelopmentApiConfiguration;
use axum::Router;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_work_projection_server::public::native_r3_platform_page_layouts::{
    ContextFuture, PlatformLayoutAuthority, PlatformLayoutContext, router as layouts_router,
};
use std::{
    collections::BTreeSet,
    future::Future,
    pin::Pin,
    sync::{Arc, OnceLock},
};

/// Exact registered Platform surfaces. The owner router rejects every other
/// Host with `404 NOT_FOUND` before any authority or SQL is reached.
pub const PLATFORM_HOSTS: [&str; 2] = [
    "admin.jesadakorn.com",
    "erpx-internal.jesadakorn.com",
];

/// Retained platform-scope literals from `application/page-layouts.ts`. They
/// are workspace facts, never caller input.
const COMPANY: &str = "platform";
const BASE: &str = "/platform";
const PLATFORM_ADMIN: &str = "platform_admin";
const PLATFORM_AUDITOR: &str = "platform_auditor";

static AUTHORITY: OnceLock<Arc<dyn PlatformLayoutAuthority>> = OnceLock::new();

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLATFORM_LAYOUT_AUTHORITY_UNAVAILABLE",
        "The native Platform layout authority is unavailable.",
    )
}

fn denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PLATFORM_LAYOUT_AUTHORITY_REQUIRED",
        "A current Platform workspace is required.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

/// Register the one authoritative Platform layout resolver. The assembled
/// composition owns the Account policy, the manage-Erpx work authorizer, the
/// Control unit and the navigation widget catalogue; this slice never builds
/// those facts itself. A second registration is ignored rather than widening
/// the authority.
pub fn register_platform_layout_authority(authority: Arc<dyn PlatformLayoutAuthority>) {
    let _ = AUTHORITY.set(authority);
}

fn configured_authority() -> Arc<dyn PlatformLayoutAuthority> {
    AUTHORITY
        .get()
        .cloned()
        .unwrap_or_else(|| Arc::new(DenyAuthority))
}

/// Default when the assembled authority is not registered. It answers every
/// context request with an error, so an unregistered slice cannot read rows.
struct DenyAuthority;

impl PlatformLayoutAuthority for DenyAuthority {
    fn context<'a>(
        &'a self,
        _host: &'a str,
        _page_key: &'a str,
        _headers: &'a HeaderMap,
    ) -> ContextFuture<'a, PlatformLayoutContext> {
        Box::pin(async { Err(unavailable()) })
    }
}

pub type FactsFuture<'a> =
    Pin<Box<dyn Future<Output = Result<PlatformFacts, BusinessError>> + Send + 'a>>;

/// Per-request facts equivalent to the retained TS manage-Erpx context and
/// layout authority facts. Only the page key is transport input; every other
/// member must come from the registered composition resolver.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlatformFacts {
    pub user: String,
    pub role: String,
    pub assignment: String,
    pub allowed_widget_ids: BTreeSet<String>,
}

/// The assembled composition resolves session, Platform selection and the
/// role's widget allow-list from its already verified Control authority.
pub trait PlatformFactsResolver: Send + Sync {
    fn facts<'a>(
        &'a self,
        host: &'a str,
        page_key: &'a str,
        headers: &'a HeaderMap,
    ) -> FactsFuture<'a>;
}

/// Concrete [`PlatformLayoutAuthority`] built from those facts. The retained
/// scope is `platform` / `/platform` and publishing is granted only to the
/// current `platform_admin`, exactly as in the TypeScript read.
pub struct PlatformFactsAuthority<R> {
    resolver: R,
}

impl<R> PlatformFactsAuthority<R> {
    pub fn new(resolver: R) -> Self {
        Self { resolver }
    }
}

impl<R: PlatformFactsResolver> PlatformLayoutAuthority for PlatformFactsAuthority<R> {
    fn context<'a>(
        &'a self,
        host: &'a str,
        page_key: &'a str,
        headers: &'a HeaderMap,
    ) -> ContextFuture<'a, PlatformLayoutContext> {
        Box::pin(async move {
            let facts = self.resolver.facts(host, page_key, headers).await?;
            if !valid_id(&facts.user)
                || !valid_id(&facts.assignment)
                || !matches!(facts.role.as_str(), PLATFORM_ADMIN | PLATFORM_AUDITOR)
                || facts.allowed_widget_ids.is_empty()
                || facts
                    .allowed_widget_ids
                    .iter()
                    .any(|id| !valid_id(id))
            {
                return Err(denied());
            }
            Ok(PlatformLayoutContext {
                company: COMPANY.to_owned(),
                user: facts.user,
                base: BASE.to_owned(),
                allowed_widget_ids: facts.allowed_widget_ids,
                can_publish: facts.role == PLATFORM_ADMIN,
            })
        })
    }
}

fn target_hosts() -> Vec<String> {
    PLATFORM_HOSTS.iter().map(|host| (*host).to_owned()).collect()
}

/// Native lane mount convention: `pools[0]` is Control, `pools[i + 1]` is
/// `config.holdings[i]`. The Control pool is the only one this slice uses.
fn pools_match(holding_count: usize, pool_count: usize) -> bool {
    pool_count == holding_count + 1
}

fn control_pool<'a>(config: &DevelopmentApiConfiguration, pools: &'a [DatabasePool]) -> Result<&'a DatabasePool, &'static str> {
    if !pools_match(config.holdings.len(), pools.len()) || pools.is_empty() {
        return Err("PRIVATE_API_PLATFORM_LAYOUTS_R3_POOL_MISMATCH");
    }
    Ok(&pools[0])
}

/// Merge the owner's GET-only Platform page-layout router into the private API.
/// POST is deliberately not mounted: the advisory-lock/receipt writer stays
/// TypeScript-owned until its own migration.
pub fn mount(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    let control = control_pool(config, pools)?;
    let read = layouts_router(target_hosts(), control.clone(), configured_authority())
        .map_err(|_| "PRIVATE_API_PLATFORM_LAYOUTS_R3_ROUTE_INVALID")?;
    Ok(router.merge(read))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;

    fn block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    struct Fixed {
        facts: PlatformFacts,
    }

    impl PlatformFactsResolver for Fixed {
        fn facts<'a>(
            &'a self,
            _host: &'a str,
            _page_key: &'a str,
            _headers: &'a HeaderMap,
        ) -> FactsFuture<'a> {
            let facts = self.facts.clone();
            Box::pin(async move { Ok(facts) })
        }
    }

    fn facts(role: &str, widgets: &[&str]) -> PlatformFacts {
        PlatformFacts {
            user: "user-1".into(),
            role: role.into(),
            assignment: "platform-assignment".into(),
            allowed_widget_ids: widgets.iter().map(|id| (*id).to_owned()).collect(),
        }
    }

    #[test]
    fn hosts_are_the_two_registered_platform_surfaces() {
        assert_eq!(target_hosts(), [
            "admin.jesadakorn.com".to_owned(),
            "erpx-internal.jesadakorn.com".to_owned(),
        ]);
    }

    #[test]
    fn platform_admin_facts_build_the_retained_platform_context() {
        let authority = PlatformFactsAuthority::new(Fixed {
            facts: facts(PLATFORM_ADMIN, &["w1", "w2"]),
        });
        let headers = HeaderMap::new();
        let context = block_on(authority.context(
            "admin.jesadakorn.com",
            "people-directory",
            &headers,
        ))
        .unwrap();
        assert_eq!(context.company, "platform");
        assert_eq!(context.user, "user-1");
        assert_eq!(context.base, "/platform");
        assert_eq!(context.allowed_widget_ids.len(), 2);
        assert!(context.can_publish);
    }

    #[test]
    fn auditor_and_unknown_roles_are_bound() {
        let headers = HeaderMap::new();
        let auditor = PlatformFactsAuthority::new(Fixed {
            facts: facts(PLATFORM_AUDITOR, &["w1"]),
        });
        assert!(!block_on(auditor.context("erpx-internal.jesadakorn.com", "executive", &headers))
            .unwrap()
            .can_publish);
        for role in ["employee", "", "../bad"] {
            let authority = PlatformFactsAuthority::new(Fixed {
                facts: facts(role, &["w1"]),
            });
            assert_eq!(
                block_on(authority.context("admin.jesadakorn.com", "executive", &headers))
                    .unwrap_err()
                    .code,
                "PLATFORM_LAYOUT_AUTHORITY_REQUIRED"
            );
        }
    }

    #[test]
    fn missing_facts_fail_closed() {
        let headers = HeaderMap::new();
        let authority = PlatformFactsAuthority::new(Fixed {
            facts: facts(PLATFORM_ADMIN, &[]),
        });
        assert_eq!(
            block_on(authority.context("admin.jesadakorn.com", "executive", &headers))
                .unwrap_err()
                .code,
            "PLATFORM_LAYOUT_AUTHORITY_REQUIRED"
        );
        let deny = DenyAuthority;
        let error = block_on(deny.context("admin.jesadakorn.com", "executive", &headers))
            .unwrap_err();
        assert_eq!(error.code, "PLATFORM_LAYOUT_AUTHORITY_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn control_pool_must_match_the_registered_holding_count() {
        assert!(pools_match(0, 1));
        assert!(pools_match(2, 3));
        assert!(!pools_match(0, 0));
        assert!(!pools_match(2, 2));
        assert!(!pools_match(2, 4));
    }
}
