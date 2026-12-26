//! Owner-local [`PushActorPort`] backed by the gateway-trusted context
//! headers, mirroring the Planning package-obligations header-session
//! precedent (`HeaderPlanningPackageObligationsSession`).
//!
//! The private gateway admits a push-session request only after verifying
//! the work session and forwards exactly one bounded value of each:
//! - `x-erpx-context-company` -> [`PushActor::company_id`]
//! - `x-erpx-context-user` -> [`PushActor::user_id`]
//! - `x-erpx-context-session` -> [`PushActor::session_id`] (the selected
//!   work-role session, as the lane-16 push read already receives it)
//!
//! Exact Host/Holding scope: the unique `Host` header must equal the
//! registered target host handed to the port, and the configured form
//! additionally pins the host, the Holding slug and the Holding company
//! (`holding_company_id`). Any missing, duplicated, malformed, overlong
//! or foreign value fails closed with `UNAUTHENTICATED` (401); no actor
//! is ever minted from partial context. `current_session` collapses the
//! same failures to `None`, which the backend answers with the same 401.
//! This adapter is pool-independent: it parses headers only.
//!
//! Binding map for the lead mount (one per registered Holding target,
//! passed as the `actors` argument of `LocalPushSessionBackend::new`):
//! `Arc::new(HeaderPushActorPort::new(host, holding_slug, Some(holding_company_id))?)`
//! The unscoped [`HeaderPushActorPort::default`] form parses the same
//! headers against the trait-passed target host/slug only and pins no
//! company; prefer the configured form. Seal/host-origin configuration
//! stays separate in `LocalPushSessionPorts`.
//!
//! The header port above trusts gateway-forwarded context. The real
//! bindable form is [`SessionPushActorPort`] over
//! [`HoldingPushIdentityPort`]: it resolves the Account session through
//! `HoldingWorkAuthorizer` + `parse_inbound_account_request` (the files
//! derivative-actor pattern) and supplies both the `PushActor` and the
//! `PushQueuedAuthorityFacts` witness facts from that one resolution.
use crate::adapters::native_lane_16::valid_identifier;
use crate::adapters::push_session_backend::{
    PushActorPort, PushQueuedAuthorityFacts, ResolvedPushActor,
};
use crate::adapters::push_session_http::PushSessionHttpFuture;
use crate::application::push_session::PushActor;
use crate::domain::push_session::unauthenticated;
use erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request;
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
    WorkPermissionRequirement,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_identity_access_server::public::{AccountPolicy, RequestAudience};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, HeaderValue, header};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::PgConnection;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_SESSION: HeaderName = HeaderName::from_static("x-erpx-context-session");

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PUSH_SESSION_ACTOR_CONFIGURATION_INVALID",
        "Use an exact registered Holding host, slug and company.",
    )
}

/// The one value of a header, or `None` when it is absent, duplicated or
/// not visible text, so callers fail closed on every drift shape.
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first.to_str().ok()
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.chars().count() <= 253
        && !host
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '@'))
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
}

fn identifier(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    unique_header(headers, name).filter(|value| valid_identifier(value))
}

/// Real [`PushActorPort`] for gateway-forwarded push-session requests.
/// The `Default` form pins nothing and checks the trait-passed exact
/// target; [`Self::new`] additionally pins host, slug and company.
#[derive(Clone, Debug, Default)]
pub struct HeaderPushActorPort {
    host: Option<String>,
    holding_slug: Option<String>,
    holding_company_id: Option<String>,
}

impl HeaderPushActorPort {
    /// Exact-scope form: only this host, Holding slug and (when supplied)
    /// Holding company resolve; anything else fails closed with 401.
    pub fn new(
        host: &str,
        holding_slug: &str,
        holding_company_id: Option<&str>,
    ) -> Result<Self, BusinessError> {
        if !valid_host(host) || !valid_slug(holding_slug) {
            return Err(configuration_invalid());
        }
        if let Some(company) = holding_company_id
            && !valid_identifier(company)
        {
            return Err(configuration_invalid());
        }
        Ok(Self {
            host: Some(host.to_owned()),
            holding_slug: Some(holding_slug.to_owned()),
            holding_company_id: holding_company_id.map(str::to_owned),
        })
    }

    fn scope_matches(&self, headers: &HeaderMap, host: &str, holding_slug: &str) -> bool {
        if !valid_host(host) || !valid_slug(holding_slug) {
            return false;
        }
        if self.host.as_deref().is_some_and(|pinned| pinned != host) {
            return false;
        }
        if self
            .holding_slug
            .as_deref()
            .is_some_and(|pinned| pinned != holding_slug)
        {
            return false;
        }
        unique_header(headers, header::HOST) == Some(host)
    }
}

impl PushActorPort for HeaderPushActorPort {
    fn work_actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> PushSessionHttpFuture<'a, PushActor> {
        Box::pin(async move {
            if !self.scope_matches(headers, host, holding_slug) {
                return Err(unauthenticated());
            }
            let company_id = identifier(headers, CONTEXT_COMPANY)
                .filter(|value| {
                    self.holding_company_id
                        .as_deref()
                        .is_none_or(|pinned| pinned == *value)
                })
                .ok_or_else(unauthenticated)?;
            let user_id = identifier(headers, CONTEXT_USER).ok_or_else(unauthenticated)?;
            let session_id = identifier(headers, CONTEXT_SESSION).ok_or_else(unauthenticated)?;
            Ok(PushActor {
                company_id: company_id.to_owned(),
                user_id: user_id.to_owned(),
                session_id: Some(session_id.to_owned()),
            })
        })
    }

    fn current_session<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> PushSessionHttpFuture<'a, Option<(String, String)>> {
        Box::pin(async move {
            if !self.scope_matches(headers, host, holding_slug) {
                return Ok(None);
            }
            let user = identifier(headers, CONTEXT_USER);
            let session = identifier(headers, CONTEXT_SESSION);
            Ok(match (user, session) {
                (Some(user), Some(session)) => Some((user.to_owned(), session.to_owned())),
                _ => None,
            })
        })
    }

    fn holding_company_id<'a>(
        &'a self,
        holding_slug: &'a str,
    ) -> PushSessionHttpFuture<'a, Option<String>> {
        let resolved = match (&self.holding_slug, &self.holding_company_id) {
            (Some(slug), Some(company)) if slug == holding_slug => Some(company.clone()),
            _ => None,
        };
        Box::pin(async move { Ok(resolved) })
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_PUSH_SESSION_UNAVAILABLE",
        "A native push session operation is not available.",
    )
}

fn valid_permission(permission: &str) -> bool {
    !permission.is_empty()
        && permission.chars().count() <= 256
        && permission.chars().all(|c| !c.is_control())
}

/// Identity facts verified inside the authorizer unit. This is the only
/// input to `PushActor` / `PushQueuedAuthorityFacts` construction for the
/// session-backed port; nothing here is derived from request headers.
#[derive(Clone, Debug)]
pub struct PushIdentityFacts {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}

fn facts_from_context(actor: &AuthorizedWorkContext) -> PushIdentityFacts {
    let selection = actor.selection();
    let assignment = selection.assignment();
    let workspace = selection.workspace();
    PushIdentityFacts {
        user_id: actor.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace.branch_id.as_ref().map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        session_id: actor.session_id().as_str().to_owned(),
        revision: selection.revision(),
        assignment_version: assignment.version,
    }
}

fn facts_valid(facts: &PushIdentityFacts) -> bool {
    !facts.user_id.is_empty()
        && !facts.assignment_id.is_empty()
        && !facts.role.is_empty()
        && !facts.company_id.is_empty()
        && !facts.session_id.is_empty()
        && facts.revision >= 1
        && facts.assignment_version >= 1
}

/// Map verified Identity facts to the application `PushActor`. Fails
/// closed on any empty fact or zero revision/version.
pub fn push_actor_from_facts(facts: &PushIdentityFacts) -> Result<PushActor, BusinessError> {
    if !facts_valid(facts) {
        return Err(unavailable());
    }
    Ok(PushActor {
        company_id: facts.company_id.clone(),
        user_id: facts.user_id.clone(),
        session_id: Some(facts.session_id.clone()),
    })
}

/// Map the same verified facts to the queued preferences witness facts.
/// `permission` is composition configuration (the queued permission the
/// preferences save re-checks), validated here before any use.
pub fn push_queued_from_facts(
    facts: &PushIdentityFacts,
    permission: &str,
) -> Result<PushQueuedAuthorityFacts, BusinessError> {
    if !facts_valid(facts) {
        return Err(unavailable());
    }
    if !valid_permission(permission) {
        return Err(configuration_invalid());
    }
    Ok(PushQueuedAuthorityFacts {
        assignment_id: facts.assignment_id.clone(),
        role: facts.role.clone(),
        permission: permission.to_owned(),
        queued_assignment_version: Some(facts.assignment_version),
        branch_id: facts.branch_id.clone(),
        department_id: facts.department_id.clone(),
        revision: facts.revision,
        assignment_version: facts.assignment_version,
    })
}

/// Session proof input built only from validated bridge facts: the exact
/// registered host, the claimed company and the raw Cookie header value.
pub struct PushIdentityRequest<'a> {
    pub host: &'a str,
    pub company_id: &'a str,
    pub cookie: &'a str,
}

/// The Identity port composition binds to [`SessionPushActorPort`]. The
/// production implementation is [`HoldingPushIdentityPort`]; tests may use
/// a fake returning fixed facts.
pub trait PushIdentityPort: Send + Sync {
    fn resolve_facts<'a>(
        &'a self,
        request: PushIdentityRequest<'a>,
    ) -> PushSessionHttpFuture<'a, PushIdentityFacts>;
}

/// Production Identity port over `HoldingWorkAuthorizer`, mirroring the
/// files `HoldingDerivativeIdentityPort`: the canonical inbound parser
/// turns the exact Host/Cookie headers into a `DeviceProof`, and the
/// authorizer verifies the current session, selected assignment and role
/// inside its own transaction.
pub struct HoldingPushIdentityPort {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: AccountPolicy,
}

impl HoldingPushIdentityPort {
    pub fn new(authorizer: Arc<HoldingWorkAuthorizer>, policy: AccountPolicy) -> Self {
        Self { authorizer, policy }
    }
}

impl PushIdentityPort for HoldingPushIdentityPort {
    fn resolve_facts<'a>(
        &'a self,
        request: PushIdentityRequest<'a>,
    ) -> PushSessionHttpFuture<'a, PushIdentityFacts> {
        Box::pin(async move {
            let mut headers = HeaderMap::new();
            headers.insert(
                header::HOST,
                HeaderValue::from_str(request.host).map_err(|_| unavailable())?,
            );
            headers.insert(
                header::COOKIE,
                HeaderValue::from_str(request.cookie).map_err(|_| unauthenticated())?,
            );
            let parsed = parse_inbound_account_request(&self.policy, &headers)?;
            if !matches!(parsed.audience(), RequestAudience::Holding { .. }) {
                return Err(unauthenticated());
            }
            let proof = parsed.into_proof();
            let workspace = HoldingWorkspaceRequest {
                company_id: CompanyId::new(request.company_id.to_owned())?,
                branch_slug: None,
                department_slug: None,
                expected: None,
                mutation: false,
            };
            let access = WorkAuthorizationRequest {
                permission: WorkPermissionRequirement::SelectedAssignment,
                module: None,
                destination: "/api/v1/holdings/{holding_slug}/push".to_owned(),
                api: true,
            };
            self.authorizer
                .execute(
                    request.host,
                    proof,
                    workspace,
                    access,
                    |_connection: &mut PgConnection, actor: &AuthorizedWorkContext| {
                        let facts = facts_from_context(actor);
                        Box::pin(async move { Ok(facts) })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(e) => e,
                    PgTransactionError::Persistence(_) => unavailable(),
                })
        })
    }
}

/// Session-backed [`PushActorPort`]: resolves the Account session through
/// a [`PushIdentityPort`] instead of trusting gateway context headers.
/// The context company claim is required and binder-checked against the
/// verified facts; user/session claims, when present, must also match.
/// Missing cookie/company, a foreign host/slug scope, a binder mismatch
/// or zero-revision facts fail closed before any actor exists.
///
/// Binding map for the lead mount (one per registered Holding target):
/// `Arc::new(SessionPushActorPort::new(Arc::new(HoldingPushIdentityPort::new(authorizer, policy)), host, holding_slug, Some(holding_company_id), permission)?)`
/// passed as the `actors` argument of `LocalPushSessionBackend::new`.
/// `resolved_actor` reuses the one resolution for the preferences witness,
/// so no static queued snapshot is configured. `current_session` runs the
/// same resolution and collapses every failure to `None`.
pub struct SessionPushActorPort<P: PushIdentityPort> {
    port: Arc<P>,
    host: String,
    holding_slug: String,
    holding_company_id: Option<String>,
    permission: String,
}

impl<P: PushIdentityPort> SessionPushActorPort<P> {
    pub fn new(
        port: Arc<P>,
        host: &str,
        holding_slug: &str,
        holding_company_id: Option<&str>,
        permission: &str,
    ) -> Result<Self, BusinessError> {
        if !valid_host(host) || !valid_slug(holding_slug) || !valid_permission(permission) {
            return Err(configuration_invalid());
        }
        if let Some(company) = holding_company_id
            && !valid_identifier(company)
        {
            return Err(configuration_invalid());
        }
        Ok(Self {
            port,
            host: host.to_owned(),
            holding_slug: holding_slug.to_owned(),
            holding_company_id: holding_company_id.map(str::to_owned),
            permission: permission.to_owned(),
        })
    }

    async fn resolve(
        &self,
        headers: &HeaderMap,
        host: &str,
        holding_slug: &str,
    ) -> Result<ResolvedPushActor, BusinessError> {
        if host != self.host || holding_slug != self.holding_slug {
            return Err(unauthenticated());
        }
        if unique_header(headers, header::HOST) != Some(host) {
            return Err(unauthenticated());
        }
        let cookie = unique_header(headers, header::COOKIE)
            .filter(|value| !value.is_empty() && value.chars().count() <= 8192)
            .ok_or_else(unauthenticated)?;
        let company_id = identifier(headers, CONTEXT_COMPANY)
            .filter(|value| {
                self.holding_company_id
                    .as_deref()
                    .is_none_or(|pinned| pinned == *value)
            })
            .ok_or_else(unauthenticated)?;
        let facts = self
            .port
            .resolve_facts(PushIdentityRequest {
                host,
                company_id,
                cookie,
            })
            .await?;
        if !facts_valid(&facts) {
            return Err(unavailable());
        }
        let claim_mismatch = |name: HeaderName, actual: &str| {
            identifier(headers, name).is_some_and(|claim| claim != actual)
        };
        if facts.company_id != company_id
            || claim_mismatch(CONTEXT_USER, &facts.user_id)
            || claim_mismatch(CONTEXT_SESSION, &facts.session_id)
        {
            return Err(unauthenticated());
        }
        Ok(ResolvedPushActor {
            actor: push_actor_from_facts(&facts)?,
            queued: push_queued_from_facts(&facts, &self.permission)?,
        })
    }
}

impl<P: PushIdentityPort> PushActorPort for SessionPushActorPort<P> {
    fn work_actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> PushSessionHttpFuture<'a, PushActor> {
        Box::pin(async move { Ok(self.resolve(headers, host, holding_slug).await?.actor) })
    }

    fn resolved_actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> PushSessionHttpFuture<'a, Option<ResolvedPushActor>> {
        Box::pin(async move { Ok(Some(self.resolve(headers, host, holding_slug).await?)) })
    }

    fn current_session<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> PushSessionHttpFuture<'a, Option<(String, String)>> {
        Box::pin(async move {
            Ok(match self.resolve(headers, host, holding_slug).await {
                Ok(resolved) => resolved.actor.session_id.map(|session_id| {
                    (resolved.actor.user_id.clone(), session_id)
                }),
                Err(_) => None,
            })
        })
    }

    fn holding_company_id<'a>(
        &'a self,
        holding_slug: &'a str,
    ) -> PushSessionHttpFuture<'a, Option<String>> {
        let resolved = if holding_slug == self.holding_slug {
            self.holding_company_id.clone()
        } else {
            None
        };
        Box::pin(async move { Ok(resolved) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                name.parse::<HeaderName>().unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    fn good_headers() -> HeaderMap {
        headers(&[
            ("host", "acme.example.test"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-session", "session-1"),
        ])
    }

    fn pinned() -> HeaderPushActorPort {
        HeaderPushActorPort::new("acme.example.test", "acme", Some("company-1")).unwrap()
    }

    #[tokio::test]
    async fn push_header_actor_resolves_exact_scope() {
        let port = pinned();
        let actor = port
            .work_actor(&good_headers(), "acme.example.test", "acme")
            .await
            .unwrap();
        assert_eq!(
            actor,
            PushActor {
                company_id: "company-1".into(),
                user_id: "user-1".into(),
                session_id: Some("session-1".into()),
            }
        );
        assert_eq!(
            port.holding_company_id("acme").await.unwrap(),
            Some("company-1".to_owned())
        );
        assert_eq!(port.holding_company_id("other").await.unwrap(), None);
        assert_eq!(
            port.current_session(&good_headers(), "acme.example.test", "acme")
                .await
                .unwrap(),
            Some(("user-1".to_owned(), "session-1".to_owned()))
        );
    }

    #[tokio::test]
    async fn push_header_actor_fails_closed_401_on_missing_or_foreign_context() {
        let port = pinned();
        let cases: Vec<HeaderMap> = vec![
            headers(&[("host", "acme.example.test")]),
            headers(&[
                ("host", "acme.example.test"),
                ("x-erpx-context-company", "foreign"),
                ("x-erpx-context-user", "user-1"),
                ("x-erpx-context-session", "session-1"),
            ]),
            headers(&[
                ("host", "acme.example.test"),
                ("x-erpx-context-company", "company-1"),
                ("x-erpx-context-user", ""),
                ("x-erpx-context-session", "session-1"),
            ]),
            headers(&[
                ("host", "acme.example.test"),
                ("x-erpx-context-company", "company-1"),
                ("x-erpx-context-user", "user-1"),
            ]),
            headers(&[
                ("x-erpx-context-company", "company-1"),
                ("x-erpx-context-user", "user-1"),
                ("x-erpx-context-session", "session-1"),
            ]),
        ];
        for map in &cases {
            let error = port
                .work_actor(map, "acme.example.test", "acme")
                .await
                .unwrap_err();
            assert_eq!(error.code, "UNAUTHENTICATED");
            assert_eq!(error.kind, FailureKind::Unauthenticated);
        }
        // Wrong registered host/slug scope fails closed even with good headers.
        let other_host = headers(&[
            ("host", "other.example.test"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-session", "session-1"),
        ]);
        let_forbidden(&port, &other_host, "other.example.test", "acme").await;
        let_forbidden(&port, &good_headers(), "other.example.test", "acme").await;
        let_forbidden(&port, &good_headers(), "acme.example.test", "other").await;
        assert_eq!(
            port.current_session(&cases[0], "acme.example.test", "acme")
                .await
                .unwrap(),
            None
        );
    }

    async fn let_forbidden(port: &HeaderPushActorPort, map: &HeaderMap, host: &str, slug: &str) {
        let error = port.work_actor(map, host, slug).await.unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED", "{host}/{slug}");
    }

    #[tokio::test]
    async fn push_header_actor_rejects_duplicate_and_malformed_values() {
        let port = pinned();
        let mut duplicated = good_headers();
        duplicated.append(
            CONTEXT_USER,
            HeaderValue::from_static("user-2"),
        );
        assert_eq!(
            port.work_actor(&duplicated, "acme.example.test", "acme")
                .await
                .unwrap_err()
                .code,
            "UNAUTHENTICATED"
        );
        assert_eq!(
            port.current_session(&duplicated, "acme.example.test", "acme")
                .await
                .unwrap(),
            None
        );
        let overlong = "x".repeat(201);
        let malformed = headers(&[
            ("host", "acme.example.test"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", overlong.as_str()),
            ("x-erpx-context-session", "session-1"),
        ]);
        assert_eq!(
            port.work_actor(&malformed, "acme.example.test", "acme")
                .await
                .unwrap_err()
                .code,
            "UNAUTHENTICATED"
        );
    }

    #[tokio::test]
    async fn push_header_actor_default_parses_trait_scope_without_company_pin() {
        let port = HeaderPushActorPort::default();
        let actor = port
            .work_actor(&good_headers(), "acme.example.test", "acme")
            .await
            .unwrap();
        assert_eq!(actor.company_id, "company-1");
        assert_eq!(port.holding_company_id("acme").await.unwrap(), None);
    }

    #[test]
    fn push_header_actor_rejects_invalid_configuration() {
        assert_eq!(
            HeaderPushActorPort::new("", "acme", None).unwrap_err().code,
            "PUSH_SESSION_ACTOR_CONFIGURATION_INVALID"
        );
        assert!(HeaderPushActorPort::new("acme.example.test", "Bad Slug", None).is_err());
        assert!(HeaderPushActorPort::new("acme.example.test", "acme", Some("")).is_err());
        assert!(HeaderPushActorPort::new("acme.example.test", "acme", Some("company-1")).is_ok());
    }

    struct FixedPushIdentityPort(PushIdentityFacts);

    impl PushIdentityPort for FixedPushIdentityPort {
        fn resolve_facts<'a>(
            &'a self,
            _request: PushIdentityRequest<'a>,
        ) -> PushSessionHttpFuture<'a, PushIdentityFacts> {
            let facts = self.0.clone();
            Box::pin(async move { Ok(facts) })
        }
    }

    fn identity_facts() -> PushIdentityFacts {
        PushIdentityFacts {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "employee".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            session_id: "session-1".to_owned(),
            revision: 3,
            assignment_version: 2,
        }
    }

    fn session_headers() -> HeaderMap {
        headers(&[
            ("host", "acme.example.test"),
            ("cookie", "__Host-erpx-product=session-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-session", "session-1"),
        ])
    }

    fn session_port(
        facts: PushIdentityFacts,
    ) -> SessionPushActorPort<FixedPushIdentityPort> {
        SessionPushActorPort::new(
            Arc::new(FixedPushIdentityPort(facts)),
            "acme.example.test",
            "acme",
            Some("company-1"),
            "collaboration.push.preferences",
        )
        .unwrap()
    }

    #[tokio::test]
    async fn session_actor_resolves_actor_and_queued_facts_from_session() {
        let port = session_port(identity_facts());
        let resolved = port
            .resolved_actor(&session_headers(), "acme.example.test", "acme")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            resolved.actor,
            PushActor {
                company_id: "company-1".into(),
                user_id: "user-1".into(),
                session_id: Some("session-1".into()),
            }
        );
        assert_eq!(resolved.queued.assignment_id, "assignment-1");
        assert_eq!(resolved.queued.role, "employee");
        assert_eq!(resolved.queued.permission, "collaboration.push.preferences");
        assert_eq!(resolved.queued.revision, 3);
        assert_eq!(resolved.queued.assignment_version, 2);
        assert_eq!(resolved.queued.queued_assignment_version, Some(2));
        assert_eq!(
            port.work_actor(&session_headers(), "acme.example.test", "acme")
                .await
                .unwrap(),
            resolved.actor
        );
        assert_eq!(
            port.holding_company_id("acme").await.unwrap(),
            Some("company-1".to_owned())
        );
        assert_eq!(port.holding_company_id("other").await.unwrap(), None);
        assert_eq!(
            port.current_session(&session_headers(), "acme.example.test", "acme")
                .await
                .unwrap(),
            Some(("user-1".to_owned(), "session-1".to_owned()))
        );
    }

    #[tokio::test]
    async fn session_actor_fails_closed_without_cookie_company_or_slug() {
        let port = session_port(identity_facts());
        // Missing Cookie: claims alone never mint an actor.
        let no_cookie = headers(&[
            ("host", "acme.example.test"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-session", "session-1"),
        ]);
        assert_eq!(
            port.work_actor(&no_cookie, "acme.example.test", "acme")
                .await
                .unwrap_err()
                .code,
            "UNAUTHENTICATED"
        );
        assert_eq!(
            port.current_session(&no_cookie, "acme.example.test", "acme")
                .await
                .unwrap(),
            None
        );
        // Missing company claim.
        let no_company = headers(&[
            ("host", "acme.example.test"),
            ("cookie", "__Host-erpx-product=session-1"),
        ]);
        assert_eq!(
            port.work_actor(&no_company, "acme.example.test", "acme")
                .await
                .unwrap_err()
                .code,
            "UNAUTHENTICATED"
        );
        // Foreign slug scope and foreign pinned company claim.
        assert_eq!(
            port.work_actor(&session_headers(), "acme.example.test", "other")
                .await
                .unwrap_err()
                .code,
            "UNAUTHENTICATED"
        );
        let foreign_company = headers(&[
            ("host", "acme.example.test"),
            ("cookie", "__Host-erpx-product=session-1"),
            ("x-erpx-context-company", "foreign"),
        ]);
        assert_eq!(
            port.work_actor(&foreign_company, "acme.example.test", "acme")
                .await
                .unwrap_err()
                .code,
            "UNAUTHENTICATED"
        );
    }

    #[tokio::test]
    async fn session_actor_fails_closed_on_zero_revision_and_claim_mismatch() {
        let mut zero_revision = identity_facts();
        zero_revision.revision = 0;
        let port = session_port(zero_revision);
        assert_eq!(
            port.work_actor(&session_headers(), "acme.example.test", "acme")
                .await
                .unwrap_err()
                .code,
            "NATIVE_PUSH_SESSION_UNAVAILABLE"
        );
        // Verified facts for another company than the claim.
        let mut foreign = identity_facts();
        foreign.company_id = "company-2".to_owned();
        let port = session_port(foreign);
        assert_eq!(
            port.work_actor(&session_headers(), "acme.example.test", "acme")
                .await
                .unwrap_err()
                .code,
            "UNAUTHENTICATED"
        );
        // Forged user claim disagrees with the verified facts.
        let forged_user = headers(&[
            ("host", "acme.example.test"),
            ("cookie", "__Host-erpx-product=session-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "someone-else"),
            ("x-erpx-context-session", "session-1"),
        ]);
        let port = session_port(identity_facts());
        assert_eq!(
            port.work_actor(&forged_user, "acme.example.test", "acme")
                .await
                .unwrap_err()
                .code,
            "UNAUTHENTICATED"
        );
    }

    #[test]
    fn session_facts_map_branch_scope_and_reject_bad_configuration() {
        let mut scoped = identity_facts();
        scoped.branch_id = Some("branch-1".to_owned());
        let queued = push_queued_from_facts(&scoped, "collaboration.push.preferences").unwrap();
        assert_eq!(queued.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(
            push_queued_from_facts(&identity_facts(), "").unwrap_err().code,
            "PUSH_SESSION_ACTOR_CONFIGURATION_INVALID"
        );
        let zero_version = PushIdentityFacts {
            assignment_version: 0,
            ..identity_facts()
        };
        assert_eq!(
            push_actor_from_facts(&zero_version).unwrap_err().code,
            "NATIVE_PUSH_SESSION_UNAVAILABLE"
        );
        assert!(SessionPushActorPort::new(
            Arc::new(FixedPushIdentityPort(identity_facts())),
            "acme.example.test",
            "acme",
            Some("company-1"),
            "",
        )
        .is_err());
    }
}
