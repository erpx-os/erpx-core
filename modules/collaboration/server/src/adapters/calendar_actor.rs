//! Owner-local [`CalendarActorPort`] implementations for the calendar
//! backend, mirroring the push-session actor ports
//! (`crate::adapters::push_session_actor`).
//!
//! - [`HeaderCalendarActorPort`] trusts only the gateway-forwarded verified
//!   context headers (`x-erpx-context-company`, `x-erpx-context-user`) the
//!   private gateway sets after verifying the work session, under an exact
//!   Host/Holding scope with an optional pinned Holding company. Branch /
//!   department lineage is not forwarded by those headers, so both stay
//!   `None` (the access root then falls back to the company).
//! - [`SessionCalendarActorPort`] is the real bindable form: it resolves
//!   the Account session through `HoldingWorkAuthorizer` +
//!   `parse_inbound_account_request` (the push-session identity pattern)
//!   and maps the verified selection lineage to [`CalendarActor`].
//!
//! Every missing, duplicated, malformed, overlong or foreign value fails
//! closed with `UNAUTHENTICATED` (401); no actor is ever minted from
//! partial context. Binding map for the lead mount (one per Holding):
//! `Arc::new(SessionCalendarActorPort::new(Arc::new(HoldingCalendarIdentityPort::new(authorizer, policy)), host, slug, Some(holding_company_id))?)`
//! passed as the `actors` argument of `CalendarBackend::new`, or the
//! header port when the gateway context headers are the verified source.
use crate::adapters::calendar_backend::{
    CalendarActorPort, configuration_invalid, unauthenticated, unavailable,
};
use crate::adapters::calendar_http::CalendarHttpFuture;
use crate::adapters::native_lane_16::valid_identifier;
use crate::application::calendar::CalendarActor;
use erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request;
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
    WorkPermissionRequirement,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_identity_access_server::public::{AccountPolicy, RequestAudience};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, header,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
use sqlx::PgConnection;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");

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
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn identifier(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    unique_header(headers, name).filter(|value| valid_identifier(value))
}

/// Real [`CalendarActorPort`] for gateway-forwarded calendar requests.
/// The `Default` form pins nothing and checks the trait-passed exact
/// target; [`Self::new`] additionally pins host, slug and company.
#[derive(Clone, Debug, Default)]
pub struct HeaderCalendarActorPort {
    host: Option<String>,
    holding_slug: Option<String>,
    holding_company_id: Option<String>,
}

impl HeaderCalendarActorPort {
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

impl CalendarActorPort for HeaderCalendarActorPort {
    fn work_actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> CalendarHttpFuture<'a, CalendarActor> {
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
            Ok(CalendarActor {
                company_id: company_id.to_owned(),
                user_id: user_id.to_owned(),
                branch_id: None,
                department_id: None,
                ..Default::default()
            })
        })
    }

    fn holding_company_id<'a>(
        &'a self,
        holding_slug: &'a str,
    ) -> CalendarHttpFuture<'a, Option<String>> {
        let resolved = match (&self.holding_slug, &self.holding_company_id) {
            (Some(slug), Some(company)) if slug == holding_slug => Some(company.clone()),
            _ => None,
        };
        Box::pin(async move { Ok(resolved) })
    }
}

/// Identity facts verified inside the authorizer unit. This is the only
/// input to [`CalendarActor`] construction for the session-backed port;
/// nothing here is derived from request headers.
#[derive(Clone, Debug)]
pub struct CalendarIdentityFacts {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
    /// Selected assignment and role for the purchase-boundary plans.
    pub assignment_id: Option<String>,
    pub role: Option<String>,
    pub role_revision: Option<i64>,
    pub identity_version: Option<i64>,
    pub emergency_until: Option<i64>,
    /// Effective permission snapshot (`iam.permissions`).
    pub permissions: Vec<String>,
    /// Retained beta-workspace gate fact.
    pub beta: bool,
    /// `iam.hrAppointmentVersion` snapshot (Slice 2 reminder capture).
    pub hr_appointment_version: Option<i64>,
    /// Registered Holding id proven by the authorizer context.
    pub holding_id: Option<String>,
    /// Verified selected-context expiry (epoch ms).
    pub expires_at: Option<i64>,
    /// Holding slug. The sealed context carries no slug getter, so
    /// this is stamped by the session port from its registered slug.
    pub holding_slug: Option<String>,
    /// Holding name snapshot member; no proven source (always `None`
    /// from the production ports today).
    pub holding_name: Option<String>,
    /// Reminder-snapshot `name` member; no proven source today.
    pub snapshot_name: Option<String>,
    /// Reminder-snapshot `email` member; no proven source today.
    pub snapshot_email: Option<String>,
    /// Reminder-snapshot `scope` object JSON text; no proven source today.
    pub snapshot_scope_json: Option<String>,
    /// Selected assignment scope kind from the verified selection.
    pub assignment_scope: Option<String>,
    /// Reminder-snapshot `inherited` member; no proven source today.
    pub snapshot_inherited: Option<bool>,
    /// Enabled module ids from the verified context.
    pub modules: Vec<String>,
}

fn facts_from_context(actor: &AuthorizedWorkContext) -> CalendarIdentityFacts {
    let selection = actor.selection();
    let assignment = selection.assignment();
    let workspace = selection.workspace();
    CalendarIdentityFacts {
        user_id: actor.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        session_id: actor.session_id().as_str().to_owned(),
        revision: selection.revision(),
        assignment_version: assignment.version,
        assignment_id: Some(assignment.id.as_str().to_owned()),
        role: Some(assignment.role.clone()),
        role_revision: Some(selection.role_revision()),
        identity_version: Some(actor.identity_version()),
        emergency_until: actor.emergency_until(),
        permissions: actor.command_iam_metadata().permissions.clone(),
        beta: actor.beta(),
        hr_appointment_version: actor.hr_appointment_version(),
        holding_id: Some(actor.holding_id().as_str().to_owned()),
        expires_at: Some(actor.expires_at()),
        holding_slug: None,
        holding_name: None,
        snapshot_name: None,
        snapshot_email: None,
        snapshot_scope_json: None,
        assignment_scope: Some(match assignment.scope_kind {
            erpx_identity_access_server::public::work_context::WorkScopeKind::Holding => "holding",
            erpx_identity_access_server::public::work_context::WorkScopeKind::Branch => "branch",
            erpx_identity_access_server::public::work_context::WorkScopeKind::Department => {
                "department"
            }
        }.to_owned()),
        snapshot_inherited: None,
        modules: actor.modules().to_vec(),
    }
}

fn facts_valid(facts: &CalendarIdentityFacts) -> bool {
    !facts.user_id.is_empty()
        && !facts.company_id.is_empty()
        && !facts.session_id.is_empty()
        && facts.revision >= 1
        && facts.assignment_version >= 1
}

/// Map verified Identity facts to the application `CalendarActor`. Fails
/// closed on any empty fact or zero revision/version.
pub fn calendar_actor_from_facts(
    facts: &CalendarIdentityFacts,
) -> Result<CalendarActor, BusinessError> {
    if !facts_valid(facts) {
        return Err(unavailable());
    }
    Ok(CalendarActor {
        company_id: facts.company_id.clone(),
        user_id: facts.user_id.clone(),
        branch_id: facts.branch_id.clone(),
        department_id: facts.department_id.clone(),
        assignment_id: facts.assignment_id.clone(),
        role: facts.role.clone(),
        assignment_version: Some(facts.assignment_version),
        role_revision: facts.role_revision,
        identity_version: facts.identity_version,
        emergency_until: facts.emergency_until,
        session_id: Some(facts.session_id.clone()),
        revision: Some(facts.revision),
        permissions: facts.permissions.clone(),
        beta: facts.beta,
        authority: true,
        hr_appointment_version: facts.hr_appointment_version,
        holding_id: facts.holding_id.clone(),
        expires_at: facts.expires_at,
        holding_slug: facts.holding_slug.clone(),
        holding_name: facts.holding_name.clone(),
        snapshot_name: facts.snapshot_name.clone(),
        snapshot_email: facts.snapshot_email.clone(),
        snapshot_scope_json: facts.snapshot_scope_json.clone(),
        assignment_scope: facts.assignment_scope.clone(),
        snapshot_inherited: facts.snapshot_inherited,
        modules: facts.modules.clone(),
    })
}

/// Session proof input built only from validated bridge facts: the exact
/// registered host, the claimed company and the raw Cookie header value.
pub struct CalendarIdentityRequest<'a> {
    pub host: &'a str,
    pub company_id: &'a str,
    pub cookie: &'a str,
}

/// The Identity port composition binds to [`SessionCalendarActorPort`].
/// The production implementation is [`HoldingCalendarIdentityPort`];
/// tests may use a fake returning fixed facts.
pub trait CalendarIdentityPort: Send + Sync {
    fn resolve_facts<'a>(
        &'a self,
        request: CalendarIdentityRequest<'a>,
    ) -> CalendarHttpFuture<'a, CalendarIdentityFacts>;
}

/// Production Identity port over `HoldingWorkAuthorizer`, mirroring the
/// push-session identity port: the canonical inbound parser turns the
/// exact Host/Cookie headers into a `DeviceProof`, and the authorizer
/// verifies the current session, selected assignment and role inside its
/// own transaction.
pub struct HoldingCalendarIdentityPort {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: AccountPolicy,
}

impl HoldingCalendarIdentityPort {
    pub fn new(authorizer: Arc<HoldingWorkAuthorizer>, policy: AccountPolicy) -> Self {
        Self { authorizer, policy }
    }
}

impl CalendarIdentityPort for HoldingCalendarIdentityPort {
    fn resolve_facts<'a>(
        &'a self,
        request: CalendarIdentityRequest<'a>,
    ) -> CalendarHttpFuture<'a, CalendarIdentityFacts> {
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
                destination: "/api/v1/holdings/{holding_slug}/calendar".to_owned(),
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

/// Session-backed [`CalendarActorPort`]: resolves the Account session
/// through a [`CalendarIdentityPort`] instead of trusting gateway context
/// headers. The context company claim is required and binder-checked
/// against the verified facts; a user claim, when present, must also
/// match. Missing cookie/company, a foreign host/slug scope or a binder
/// mismatch fails closed before any actor exists.
///
/// Binding map for the lead mount (one per registered Holding target):
/// `Arc::new(SessionCalendarActorPort::new(Arc::new(HoldingCalendarIdentityPort::new(authorizer, policy)), host, holding_slug, Some(holding_company_id))?)`
/// passed as the `actors` argument of `CalendarBackend::new`.
pub struct SessionCalendarActorPort<P: CalendarIdentityPort> {
    port: Arc<P>,
    host: String,
    holding_slug: String,
    holding_company_id: Option<String>,
}

impl<P: CalendarIdentityPort> SessionCalendarActorPort<P> {
    pub fn new(
        port: Arc<P>,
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
            port,
            host: host.to_owned(),
            holding_slug: holding_slug.to_owned(),
            holding_company_id: holding_company_id.map(str::to_owned),
        })
    }

    async fn resolve(
        &self,
        headers: &HeaderMap,
        host: &str,
        holding_slug: &str,
    ) -> Result<CalendarActor, BusinessError> {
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
        let mut facts = self
            .port
            .resolve_facts(CalendarIdentityRequest {
                host,
                company_id,
                cookie,
            })
            .await?;
        // The sealed context carries no slug getter; this port's own
        // registered slug is the proven source for the snapshot member.
        if facts.holding_slug.is_none() {
            facts.holding_slug = Some(self.holding_slug.clone());
        }
        if !facts_valid(&facts) {
            return Err(unavailable());
        }
        if facts.company_id != company_id
            || identifier(headers, CONTEXT_USER).is_some_and(|claim| claim != facts.user_id)
        {
            return Err(unauthenticated());
        }
        calendar_actor_from_facts(&facts)
    }
}

impl<P: CalendarIdentityPort> CalendarActorPort for SessionCalendarActorPort<P> {
    fn work_actor<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> CalendarHttpFuture<'a, CalendarActor> {
        Box::pin(async move { self.resolve(headers, host, holding_slug).await })
    }

    fn holding_company_id<'a>(
        &'a self,
        holding_slug: &'a str,
    ) -> CalendarHttpFuture<'a, Option<String>> {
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
    use erpx_platform_shared_server::public::FailureKind;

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
        ])
    }

    fn pinned() -> HeaderCalendarActorPort {
        HeaderCalendarActorPort::new("acme.example.test", "acme", Some("company-1")).unwrap()
    }

    #[tokio::test]
    async fn calendar_header_actor_resolves_exact_scope() {
        let port = pinned();
        let actor = port
            .work_actor(&good_headers(), "acme.example.test", "acme")
            .await
            .unwrap();
        assert_eq!(
            actor,
            CalendarActor {
                company_id: "company-1".into(),
                user_id: "user-1".into(),
                branch_id: None,
                department_id: None,
                ..Default::default()
            }
        );
        assert_eq!(
            port.holding_company_id("acme").await.unwrap(),
            Some("company-1".to_owned())
        );
        assert_eq!(port.holding_company_id("other").await.unwrap(), None);
    }

    #[tokio::test]
    async fn calendar_header_actor_fails_closed_401_on_missing_or_foreign_context() {
        let port = pinned();
        let cases: Vec<HeaderMap> = vec![
            headers(&[("host", "acme.example.test")]),
            headers(&[
                ("host", "acme.example.test"),
                ("x-erpx-context-company", "foreign"),
                ("x-erpx-context-user", "user-1"),
            ]),
            headers(&[
                ("host", "acme.example.test"),
                ("x-erpx-context-company", "company-1"),
            ]),
            headers(&[
                ("x-erpx-context-company", "company-1"),
                ("x-erpx-context-user", "user-1"),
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
        for (host, slug) in [
            ("other.example.test", "acme"),
            ("acme.example.test", "other"),
        ] {
            let error = port
                .work_actor(&good_headers(), host, slug)
                .await
                .unwrap_err();
            assert_eq!(error.code, "UNAUTHENTICATED", "{host}/{slug}");
        }
    }

    #[tokio::test]
    async fn calendar_header_actor_default_parses_trait_scope_without_company_pin() {
        let port = HeaderCalendarActorPort::default();
        let actor = port
            .work_actor(&good_headers(), "acme.example.test", "acme")
            .await
            .unwrap();
        assert_eq!(actor.company_id, "company-1");
        assert_eq!(port.holding_company_id("acme").await.unwrap(), None);
    }

    #[test]
    fn calendar_header_actor_rejects_invalid_configuration() {
        assert_eq!(
            HeaderCalendarActorPort::new("", "acme", None)
                .unwrap_err()
                .code,
            "CALENDAR_ACTOR_CONFIGURATION_INVALID"
        );
        assert!(HeaderCalendarActorPort::new("acme.example.test", "Bad Slug", None).is_err());
        assert!(HeaderCalendarActorPort::new("acme.example.test", "acme", Some("")).is_err());
        assert!(
            HeaderCalendarActorPort::new("acme.example.test", "acme", Some("company-1")).is_ok()
        );
    }

    struct FixedCalendarIdentityPort(CalendarIdentityFacts);

    impl CalendarIdentityPort for FixedCalendarIdentityPort {
        fn resolve_facts<'a>(
            &'a self,
            _request: CalendarIdentityRequest<'a>,
        ) -> CalendarHttpFuture<'a, CalendarIdentityFacts> {
            let facts = self.0.clone();
            Box::pin(async move { Ok(facts) })
        }
    }

    fn identity_facts() -> CalendarIdentityFacts {
        CalendarIdentityFacts {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("department-1".into()),
            session_id: "session-1".into(),
            revision: 3,
            assignment_version: 2,
            assignment_id: Some("assignment-1".into()),
            role: Some("hr_admin".into()),
            role_revision: Some(4),
            identity_version: Some(5),
            emergency_until: None,
            permissions: vec!["calendar.announcements.publish".into()],
            beta: false,
            hr_appointment_version: Some(7),
            holding_id: Some("holding-1".into()),
            expires_at: Some(1_800_000_000_000),
            holding_slug: None,
            holding_name: None,
            snapshot_name: None,
            snapshot_email: None,
            snapshot_scope_json: None,
            assignment_scope: Some("department".into()),
            snapshot_inherited: None,
            modules: vec!["work".into()],
        }
    }

    fn session_headers() -> HeaderMap {
        headers(&[
            ("host", "acme.example.test"),
            ("cookie", "__Host-erpx-product=session-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
        ])
    }

    fn session_port(
        facts: CalendarIdentityFacts,
    ) -> SessionCalendarActorPort<FixedCalendarIdentityPort> {
        SessionCalendarActorPort::new(
            Arc::new(FixedCalendarIdentityPort(facts)),
            "acme.example.test",
            "acme",
            Some("company-1"),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn calendar_session_actor_resolves_verified_lineage() {
        let port = session_port(identity_facts());
        let actor = port
            .work_actor(&session_headers(), "acme.example.test", "acme")
            .await
            .unwrap();
        assert_eq!(
            actor,
            CalendarActor {
                company_id: "company-1".into(),
                user_id: "user-1".into(),
                branch_id: Some("branch-1".into()),
                department_id: Some("department-1".into()),
                assignment_id: Some("assignment-1".into()),
                role: Some("hr_admin".into()),
                assignment_version: Some(2),
                role_revision: Some(4),
                identity_version: Some(5),
                emergency_until: None,
                session_id: Some("session-1".into()),
                revision: Some(3),
                permissions: vec!["calendar.announcements.publish".into()],
                beta: false,
                authority: true,
                hr_appointment_version: Some(7),
                holding_id: Some("holding-1".into()),
                expires_at: Some(1_800_000_000_000),
                // Stamped by the session port from its registered slug.
                holding_slug: Some("acme".into()),
                holding_name: None,
                snapshot_name: None,
                snapshot_email: None,
                snapshot_scope_json: None,
                assignment_scope: Some("department".into()),
                snapshot_inherited: None,
                modules: vec!["work".into()],
            }
        );
        assert_eq!(
            port.holding_company_id("acme").await.unwrap(),
            Some("company-1".to_owned())
        );
        assert_eq!(port.holding_company_id("other").await.unwrap(), None);
    }

    #[tokio::test]
    async fn calendar_session_actor_fails_closed_without_cookie_company_or_slug() {
        let port = session_port(identity_facts());
        let no_cookie = headers(&[
            ("host", "acme.example.test"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
        ]);
        assert_eq!(
            port.work_actor(&no_cookie, "acme.example.test", "acme")
                .await
                .unwrap_err()
                .code,
            "UNAUTHENTICATED"
        );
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
    async fn calendar_session_actor_fails_closed_on_zero_revision_and_claim_mismatch() {
        let mut zero_revision = identity_facts();
        zero_revision.revision = 0;
        assert_eq!(
            session_port(zero_revision)
                .work_actor(&session_headers(), "acme.example.test", "acme")
                .await
                .unwrap_err()
                .code,
            "CALENDAR_DATA_UNAVAILABLE"
        );
        let mut foreign = identity_facts();
        foreign.company_id = "company-2".into();
        assert_eq!(
            session_port(foreign)
                .work_actor(&session_headers(), "acme.example.test", "acme")
                .await
                .unwrap_err()
                .code,
            "UNAUTHENTICATED"
        );
        let forged = headers(&[
            ("host", "acme.example.test"),
            ("cookie", "__Host-erpx-product=session-1"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "someone-else"),
        ]);
        assert_eq!(
            session_port(identity_facts())
                .work_actor(&forged, "acme.example.test", "acme")
                .await
                .unwrap_err()
                .code,
            "UNAUTHENTICATED"
        );
    }

    #[test]
    fn calendar_session_facts_reject_bad_configuration() {
        assert!(
            SessionCalendarActorPort::new(
                Arc::new(FixedCalendarIdentityPort(identity_facts())),
                "",
                "acme",
                None,
            )
            .is_err()
        );
        assert!(
            SessionCalendarActorPort::new(
                Arc::new(FixedCalendarIdentityPort(identity_facts())),
                "acme.example.test",
                "acme",
                Some(""),
            )
            .is_err()
        );
        let mut zero_version = identity_facts();
        zero_version.assignment_version = 0;
        assert_eq!(
            calendar_actor_from_facts(&zero_version).unwrap_err().code,
            "CALENDAR_DATA_UNAVAILABLE"
        );
    }
}
