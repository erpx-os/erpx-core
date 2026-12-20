//! Owner-local `PushSessionHttpBackend` for the push-session router.
//!
//! Composition supplies the actor/session port, the landing-path port, the
//! seal port, the preferences-witness port and the Holding pool; this
//! adapter owns only the sequencing, mirroring the retired TS route
//! (`platform/workplace/.../holdings/[holdingSlug]/push/route.ts`) and
//! `createWebPushApplication`:
//! - register: unconfigured seal -> `PUSH_DISABLED` (503) before actor, DB
//!   or validation; then actor + cross-company guard, landing path, and
//!   `register_push` on `PgPushSessionUnit` in one serializable unit.
//! - remove device: unconfigured -> `{removed:true}` without actor or DB,
//!   exactly like `removePushDevice`.
//! - current session: origin (403) before unauthenticated (401), before any
//!   pool use; a missing subscription table inside the unit is a no-op
//!   success handled by `remove_current_push_session`.
//! - preferences (`action:"preferences"`): parse, actor + cross-company
//!   guard, then `save_push_preferences` behind the preference lock on the
//!   same serializable unit. Saving retains the stored `enabled` flag and
//!   only replaces the category/quiet fields, as the TS
//!   `push_preferences_save` statement did.
//!
//! Binding map for the lead mount:
//! - `actors.work_actor`: `requireWorkContext(holdingSlug)` facts
//!   (company/user/selected work-role session). Default: fail closed.
//! - `actors.current_session`: `sessionFromRequest` facts; the Holding
//!   binding stays composition-side, as in `removeCurrentPushSession`.
//! - `actors.holding_company_id`: optional Holding->company binding; when
//!   the port supplies it, an actor from another company is rejected.
//! - `landing.inbox_path`: the TS route landing computation
//!   (`workspaceBase/inbox?tab=updates`, front-company and Holding-host
//!   variants). [`StaticPushLandingPort`] covers the plain workspace form;
//!   [`RoutePushLandingPort`] computes all three forms from registered
//!   hosts plus a [`PushFrontCompanyPort`] brand resolution.
//! - `seal`: env VAPID/data-key configuration. `None` (or unconfigured)
//!   is the TS `pushConfig() == null` state. [`ProviderPushSealPort`]
//!   (feature `push-provider`) seals through `web_push_provider`.
//! - `witness`: current Account/Holding witness for the preferences lock.
//!   [`QueuedPushPreferenceAuthority`] is the real identity-access queued
//!   permission check over [`PushActor`] facts plus configured queued
//!   facts; [`UnavailablePushPreferenceAuthority`] stays fail-closed.
use crate::adapters::http_ingress::unique_header;
use crate::adapters::push_session_http::{
    PushSessionCurrentRequest, PushSessionHttpBackend, PushSessionHttpFuture,
    PushSessionPreferencesRequest, PushSessionRegisterRequest, PushSessionRemoveDeviceRequest,
};
use crate::adapters::push_session_pg::PgPushSessionUnit;
use crate::adapters::web_push_preferences::{
    CurrentPushPreferenceAuthority, lock_push_preference_sources, save_push_preferences,
};
use crate::application::push_session::{
    PushActor, PushSessionPorts, RegisterPush, RegisterPushReceipt, RemovePushReceipt,
    SavePushPreferencesReceipt, register_push, remove_current_push_session, remove_push_device,
};
use crate::domain::push_session::{
    PushSubscriptionInput, origin_forbidden, push_disabled, unauthenticated,
};
use crate::domain::web_push::parse_push_preferences;
use erpx_identity_access_server::public::control_read_plan::{
    QueuedPermissionAuthority, QueuedWorkAuthority, require_queued_permission_authority,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, header};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, TimestampMillis};
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_PUSH_SESSION_UNAVAILABLE",
        "A native push session operation is not available.",
    )
}

fn company_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PUSH_COMPANY_FORBIDDEN",
        "This work company is not in this Holding.",
    )
}

fn landing_invalid() -> BusinessError {
    BusinessError::invalid("PUSH_LANDING_INVALID", "Choose a valid push landing path.")
}

fn landing_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PUSH_LANDING_CONFIGURATION_INVALID",
        "Use exact registered Holding and Front hosts.",
    )
}

fn front_company_invalid() -> BusinessError {
    BusinessError::invalid("INVALID_FRONT_COMPANY", "Choose a valid Front company.")
}

fn front_company_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FRONT_COMPANY_FORBIDDEN",
        "This Front company is not your selected work company.",
    )
}

fn preference_authority_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PUSH_PREFERENCE_AUTHORITY_CONFIGURATION_INVALID",
        "Use exact queued push-preference authority facts.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn valid_landing(path: &str) -> bool {
    path.starts_with('/')
        && !path.contains("://")
        && !path.contains('#')
        && path.chars().all(|c| !c.is_control() && c != ' ')
}

/// Wall clock for composition that has no clock port of its own.
pub struct SystemPushClock;

impl Clock for SystemPushClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_millis() as i64)
                .unwrap_or(0),
        )
    }
}

/// Subscription id port. Composition should supply UUIDs (the TS
/// `identifiers.next()`); the atomic default below is owner-local only.
pub trait PushIdPort: Send + Sync {
    fn next_id(&self) -> String;
}

/// Process-local fallback ids: `<millis>-<counter>`. Unique per process;
/// a multi-process composition must supply its own [`PushIdPort`].
#[derive(Default)]
pub struct AtomicPushIdPort {
    counter: AtomicU64,
}

impl PushIdPort for AtomicPushIdPort {
    fn next_id(&self) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis())
            .unwrap_or(0);
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        format!("push-sub-{now}-{n}")
    }
}

/// Actor plus the queued-authority facts verified for that same actor in
/// the same session resolution. A port that resolves real session facts
/// supplies this so the preferences witness re-checks the assignment,
/// role and session revision captured for this request, never a static
/// composition-time snapshot.
#[derive(Clone, Debug)]
pub struct ResolvedPushActor {
    pub actor: PushActor,
    pub queued: PushQueuedAuthorityFacts,
}

/// Actor/session resolution port (TS `requireWorkContext` /
/// `sessionFromRequest`). Every default fails closed: no actor is ever
/// invented, and a missing current session stays unauthenticated.
pub trait PushActorPort: Send + Sync {
    fn work_actor<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> PushSessionHttpFuture<'a, PushActor> {
        Box::pin(async { Err(unavailable()) })
    }
    fn current_session<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> PushSessionHttpFuture<'a, Option<(String, String)>> {
        Box::pin(async { Ok(None) })
    }
    /// Holding company binding, when the port resolves one. `Some` enables
    /// the cross-company guard; `None` means the port already bound the
    /// actor to this Holding (the `requireWorkContext` contract).
    fn holding_company_id<'a>(
        &'a self,
        _holding_slug: &'a str,
    ) -> PushSessionHttpFuture<'a, Option<String>> {
        Box::pin(async { Ok(None) })
    }
    /// Combined actor + queued witness facts from one real session
    /// resolution. `None` (the default) keeps the legacy split: the actor
    /// comes from [`Self::work_actor`] and the preferences witness is the
    /// backend's configured [`PushPreferenceAuthorityPort`].
    fn resolved_actor<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> PushSessionHttpFuture<'a, Option<ResolvedPushActor>> {
        Box::pin(async { Ok(None) })
    }
}

/// Fail-closed actor port: the trait defaults, verbatim.
pub struct UnavailablePushActorPort;

impl PushActorPort for UnavailablePushActorPort {}

/// Landing-path port (TS route `landingPath`). The returned path is stored
/// as `push_subscriptions.inbox_path` and must be a local absolute path.
pub trait PushLandingPort: Send + Sync {
    fn inbox_path<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
        actor: &'a PushActor,
    ) -> PushSessionHttpFuture<'a, String>;

    /// Register-aware form carrying the raw `frontCompanySlug` string from
    /// the subscribe body. Only Front-host ports consume it (the TS route
    /// reads it only on a Front host); the default ignores it and keeps
    /// the plain [`Self::inbox_path`] contract for fixed-path ports.
    fn inbox_path_for_register<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
        actor: &'a PushActor,
        _front_company_slug: Option<&'a str>,
    ) -> PushSessionHttpFuture<'a, String> {
        self.inbox_path(headers, host, holding_slug, actor)
    }
}

/// Fail-closed landing port.
pub struct UnavailablePushLandingPort;

impl PushLandingPort for UnavailablePushLandingPort {
    fn inbox_path<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
        _actor: &'a PushActor,
    ) -> PushSessionHttpFuture<'a, String> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fixed landing path, e.g. the plain workspace form
/// `/holdings/<slug>/inbox?tab=updates`. Front-app and Holding-host
/// variants stay with the composition landing port.
pub struct StaticPushLandingPort {
    path: String,
}

impl StaticPushLandingPort {
    pub fn new(path: impl Into<String>) -> Result<Self, BusinessError> {
        let path = path.into();
        if valid_landing(&path) {
            Ok(Self { path })
        } else {
            Err(landing_invalid())
        }
    }
}

impl PushLandingPort for StaticPushLandingPort {
    fn inbox_path<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
        _actor: &'a PushActor,
    ) -> PushSessionHttpFuture<'a, String> {
        Box::pin(async move { Ok(self.path.clone()) })
    }
}

fn valid_routing_host(host: &str) -> bool {
    !host.is_empty()
        && host.chars().count() <= 253
        && !host
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '@' | '?'))
}

fn valid_landing_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_path_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.chars().count() <= 128
        && !segment
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '\\' | '#' | '?'))
}

/// The TS route gate is exactly `/^[A-Za-z0-9_-]+$/` on `frontCompanySlug`.
fn valid_front_company_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// `encodeURIComponent` for one path segment (validated slugs pass through
/// unchanged; anything else is percent-encoded so the stored path stays a
/// single local path).
fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// `URLSearchParams` value encoding for the mapped `company` parameter.
fn encode_query_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'*') {
            encoded.push(byte as char);
        } else if byte == b' ' {
            encoded.push('+');
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Front apps a Front host can serve (TS `frontAppForHost`): the PMS and
/// POS product/front origins. Registration is exact-host composition data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PushFrontApp {
    Pms,
    Pos,
}

impl PushFrontApp {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pms => "pms",
            Self::Pos => "pos",
        }
    }
}

/// Selected-work scope for Front landing paths (TS `actor.scope`). The
/// registered target host/slug still binds the request; composition binds
/// the scope its selected-work resolution forwards. Default: Holding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PushLandingScope {
    Holding,
    Branch {
        branch_slug: String,
    },
    Department {
        branch_slug: Option<String>,
        department_slug: String,
    },
}

impl PushLandingScope {
    fn validate(&self) -> bool {
        match self {
            Self::Holding => true,
            Self::Branch { branch_slug } => valid_path_segment(branch_slug),
            Self::Department {
                branch_slug,
                department_slug,
            } => {
                valid_path_segment(department_slug)
                    && branch_slug.as_deref().is_none_or(valid_path_segment)
            }
        }
    }

    /// `(branch, department)` scope segments for the Front mappings.
    fn branch_department(&self) -> (Option<&str>, Option<&str>) {
        match self {
            Self::Holding => (None, None),
            Self::Branch { branch_slug } => (Some(branch_slug), None),
            Self::Department {
                branch_slug,
                department_slug,
            } => (branch_slug.as_deref(), Some(department_slug)),
        }
    }
}

/// One Front company brand row (TS `frontCompanyBrand`): the company the
/// Front slug resolves to inside one Holding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PushFrontCompany {
    pub company_id: String,
    pub company_slug: String,
}

/// Front-company resolution port. Composition reads the actual brand row
/// on its Holding connection; the default resolves nothing, so every
/// Front-host subscribe fails closed as `FRONT_COMPANY_FORBIDDEN`.
pub trait PushFrontCompanyPort: Send + Sync {
    fn front_company<'a>(
        &'a self,
        _holding_slug: &'a str,
        _front_company_slug: &'a str,
    ) -> PushSessionHttpFuture<'a, Option<PushFrontCompany>> {
        Box::pin(async { Ok(None) })
    }
}

/// Fail-closed Front-company port: no brand ever resolves.
pub struct UnavailablePushFrontCompanyPort;

impl PushFrontCompanyPort for UnavailablePushFrontCompanyPort {}

/// TS route `landingPath` port: plain workspace, Holding-host and
/// Front-host forms.
/// - Plain: `/holdings/<slug>/inbox?tab=updates`
///   (`canonicalUiHref(workspaceBase(publicScope)/inbox?tab=updates)` at
///   Holding scope; composition binds branch/department scopes through
///   [`Self::with_scope`] for the Front forms).
/// - Holding host: `holdingUiUrl(plain, companyId)` pathname+search. The
///   `inbox` destination belongs to the `apps` product (root `""`, landing
///   `home`), so the mapped form is `/apps/inbox?tab=updates&company=<id>`,
///   or `/<id>/apps/inbox?tab=updates` under company-address routing.
///   Mapping needs both the request host registered as a Holding host and
///   the path slug registered with an origin, exactly like the TS lookups.
/// - Front host: `frontCompanySlug` gate, brand resolution and company
///   match, then `frontPushLandingPath`; when the host is also a Holding
///   host the path additionally maps through `holdingFrontUiUrl`.
/// Composition supplies the exact host registrations from its origin
/// profile; unregistered hosts always take the plain form.
pub struct RoutePushLandingPort {
    holding_hosts: BTreeSet<String>,
    holding_slugs: BTreeSet<String>,
    front_hosts: BTreeMap<String, PushFrontApp>,
    company_address_routing: bool,
    scope: PushLandingScope,
    front_company: Arc<dyn PushFrontCompanyPort>,
}

impl RoutePushLandingPort {
    pub fn new(
        holding_hosts: &[String],
        holding_slugs: &[String],
        front_hosts: &[(String, PushFrontApp)],
        company_address_routing: bool,
        front_company: Arc<dyn PushFrontCompanyPort>,
    ) -> Result<Self, BusinessError> {
        let mut hosts = BTreeSet::new();
        for host in holding_hosts {
            if !valid_routing_host(host) || !hosts.insert(host.clone()) {
                return Err(landing_configuration_invalid());
            }
        }
        let mut slugs = BTreeSet::new();
        for slug in holding_slugs {
            if !valid_landing_slug(slug) || !slugs.insert(slug.clone()) {
                return Err(landing_configuration_invalid());
            }
        }
        let mut fronts = BTreeMap::new();
        for (host, app) in front_hosts {
            if !valid_routing_host(host) || fronts.insert(host.clone(), *app).is_some() {
                return Err(landing_configuration_invalid());
            }
        }
        Ok(Self {
            holding_hosts: hosts,
            holding_slugs: slugs,
            front_hosts: fronts,
            company_address_routing,
            scope: PushLandingScope::Holding,
            front_company,
        })
    }

    /// Bind the selected-work scope used by the Front forms.
    pub fn with_scope(mut self, scope: PushLandingScope) -> Result<Self, BusinessError> {
        if !scope.validate() {
            return Err(landing_configuration_invalid());
        }
        self.scope = scope;
        Ok(self)
    }

    fn front_landing_path(&self, holding_slug: &str, company_slug: &str) -> String {
        let mut segments = vec![
            encode_uri_component(holding_slug),
            encode_uri_component(company_slug),
        ];
        match &self.scope {
            PushLandingScope::Holding => segments.push("holding".into()),
            PushLandingScope::Branch { branch_slug } => {
                segments.push("branches".into());
                segments.push(encode_uri_component(branch_slug));
            }
            PushLandingScope::Department {
                branch_slug: Some(branch_slug),
                department_slug,
            } => {
                segments.push("branches".into());
                segments.push(encode_uri_component(branch_slug));
                segments.push("departments".into());
                segments.push(encode_uri_component(department_slug));
            }
            PushLandingScope::Department {
                branch_slug: None,
                department_slug,
            } => {
                segments.push("departments".into());
                segments.push(encode_uri_component(department_slug));
            }
        }
        segments.push("notifications".into());
        format!("/{}", segments.join("/"))
    }

    /// `holdingFrontUiUrl(frontPath, app)` pathname+search for the paths
    /// [`Self::front_landing_path`] builds; `None` when the path Holding
    /// has no registered origin, exactly like the TS lookup.
    fn holding_front_mapped(
        &self,
        holding_slug: &str,
        company_slug: &str,
        app: PushFrontApp,
    ) -> Option<String> {
        if !self.holding_slugs.contains(holding_slug) {
            return None;
        }
        let (branch, department) = self.scope.branch_department();
        if self.company_address_routing {
            let segments = [
                Some(company_slug),
                branch,
                department,
                Some(app.as_str()),
                Some("notifications"),
            ];
            return Some(format!(
                "/{}",
                segments.into_iter().flatten().collect::<Vec<_>>().join("/")
            ));
        }
        let mapped = match (&self.scope, branch, department) {
            (PushLandingScope::Holding, _, _) => format!(
                "/{}/notifications?company={}",
                app.as_str(),
                encode_query_value(company_slug)
            ),
            (PushLandingScope::Branch { .. }, Some(branch), None) => {
                format!("/{branch}/{}/notifications", app.as_str())
            }
            (
                PushLandingScope::Department {
                    branch_slug: Some(_),
                    ..
                },
                Some(branch),
                Some(department),
            ) => {
                format!("/{branch}/{department}/{}/notifications", app.as_str())
            }
            (
                PushLandingScope::Department {
                    branch_slug: None, ..
                },
                None,
                Some(department),
            ) => {
                format!("/departments/{department}/{}/notifications", app.as_str())
            }
            _ => return None,
        };
        Some(mapped)
    }

    /// `holdingUiUrl(plain, companyId)` pathname+search for the plain
    /// inbox path; `None` when the path Holding has no registered origin.
    fn holding_mapped(&self, holding_slug: &str, company_id: &str) -> Option<String> {
        if !self.holding_slugs.contains(holding_slug)
            || company_id.is_empty()
            || company_id
                .chars()
                .any(|c| c.is_control() || matches!(c, '\\' | '#'))
        {
            return None;
        }
        if self.company_address_routing {
            if !valid_path_segment(company_id) {
                return None;
            }
            Some(format!("/{company_id}/apps/inbox?tab=updates"))
        } else {
            Some(format!(
                "/apps/inbox?tab=updates&company={}",
                encode_query_value(company_id)
            ))
        }
    }

    async fn resolve(
        &self,
        host: &str,
        holding_slug: &str,
        actor: &PushActor,
        front_company_slug: Option<&str>,
    ) -> Result<String, BusinessError> {
        if !valid_landing_slug(holding_slug) {
            return Err(landing_invalid());
        }
        if let Some(app) = self.front_hosts.get(host).copied() {
            let slug = front_company_slug
                .filter(|value| valid_front_company_slug(value))
                .ok_or_else(front_company_invalid)?;
            let brand = self
                .front_company
                .front_company(holding_slug, slug)
                .await?
                .filter(|brand| brand.company_id == actor.company_id)
                .ok_or_else(front_company_forbidden)?;
            if !valid_path_segment(&brand.company_slug) {
                return Err(landing_invalid());
            }
            let path = self.front_landing_path(holding_slug, &brand.company_slug);
            if self.holding_hosts.contains(host)
                && let Some(mapped) =
                    self.holding_front_mapped(holding_slug, &brand.company_slug, app)
            {
                return Ok(mapped);
            }
            return Ok(path);
        }
        let plain = format!(
            "/holdings/{}/inbox?tab=updates",
            encode_uri_component(holding_slug)
        );
        if self.holding_hosts.contains(host)
            && let Some(mapped) = self.holding_mapped(holding_slug, &actor.company_id)
        {
            return Ok(mapped);
        }
        Ok(plain)
    }
}

impl PushLandingPort for RoutePushLandingPort {
    fn inbox_path<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
        actor: &'a PushActor,
    ) -> PushSessionHttpFuture<'a, String> {
        Box::pin(async move { self.resolve(host, holding_slug, actor, None).await })
    }

    fn inbox_path_for_register<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
        actor: &'a PushActor,
        front_company_slug: Option<&'a str>,
    ) -> PushSessionHttpFuture<'a, String> {
        Box::pin(async move {
            self.resolve(host, holding_slug, actor, front_company_slug)
                .await
        })
    }
}

/// Sealing port (TS `pushConfig` + `seal`). `configured()==false` is the
/// unconfigured state: registration is `PUSH_DISABLED`, device removal is
/// a no-op success.
pub trait PushSealPort: Send + Sync {
    fn configured(&self) -> bool;
    fn seal(&self, subscription: &PushSubscriptionInput) -> Result<String, BusinessError>;
}

/// `web_push_provider` seal wiring (feature `push-provider`): decodes the
/// configured 32-byte data key with `push_data_key` and seals each validated
/// subscription with `seal_subscription`, the exact Node AES-256-GCM
/// envelope `NativePushProvider::prepare` opens.
#[cfg(feature = "push-provider")]
pub struct ProviderPushSealPort {
    data_key: [u8; 32],
}

#[cfg(feature = "push-provider")]
impl ProviderPushSealPort {
    pub fn new(data_key_b64url: &str) -> Result<Self, BusinessError> {
        Ok(Self {
            data_key: crate::adapters::web_push_provider::push_data_key(data_key_b64url)?,
        })
    }
}

#[cfg(feature = "push-provider")]
impl PushSealPort for ProviderPushSealPort {
    fn configured(&self) -> bool {
        true
    }
    fn seal(&self, subscription: &PushSubscriptionInput) -> Result<String, BusinessError> {
        crate::adapters::web_push_provider::seal_subscription_js(&self.data_key, subscription)
    }
}

/// Application seal/origin port over the composition seal port. The HTTP
/// layer already pinned the exact target origin; the allowed origin here
/// is that same `https://<host>` form, matching the TS Holding-host list.
#[derive(Clone)]
pub struct LocalPushSessionPorts {
    pub seal: Option<Arc<dyn PushSealPort>>,
    pub host: String,
}

impl PushSessionPorts for LocalPushSessionPorts {
    async fn configured(&self) -> bool {
        self.seal.as_ref().is_some_and(|seal| seal.configured())
    }
    async fn allowed_origin(&self, origin: &str) -> bool {
        origin == format!("https://{}", self.host)
    }
    async fn seal(&self, subscription: &PushSubscriptionInput) -> Result<String, BusinessError> {
        match &self.seal {
            Some(seal) if seal.configured() => seal.seal(subscription),
            _ => Err(push_disabled()),
        }
    }
}

/// Current-witness port for the preferences save (composition proves the
/// Account/Holding session is still current on the unit connection).
pub trait PushPreferenceAuthorityPort: Send + Sync {
    fn require_current<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a PushActor,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// Fail-closed preferences witness.
pub struct UnavailablePushPreferenceAuthority;

impl PushPreferenceAuthorityPort for UnavailablePushPreferenceAuthority {
    fn require_current<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a PushActor,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async { Err(unavailable().into()) })
    }
}

/// Queued-assignment facts the identity-access permission check binds
/// beyond the [`PushActor`] company/user/session. Composition supplies
/// the captured values for the selected work context; empty or control-
/// bearing facts are rejected at construction, never defaulted.
#[derive(Clone, Debug)]
pub struct PushQueuedAuthorityFacts {
    pub assignment_id: String,
    pub role: String,
    pub permission: String,
    pub queued_assignment_version: Option<i64>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub revision: i64,
    pub assignment_version: i64,
}

fn valid_queued_fact(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 256 && value.chars().all(|c| !c.is_control())
}

/// Real preferences witness: re-runs the retained queued permission
/// authority (`require_queued_permission_authority`) on the caller's
/// connection with the actor's company/user/session plus the configured
/// queued facts. Business denials pass through verbatim
/// (`QUEUED_AUTHORITY_CHANGED`); persistence failures and missing actor
/// facts fail closed as unavailable before any plan runs. The caller
/// retains the source leases and serializable unit first, exactly like
/// the retained TS sequencing.
pub struct QueuedPushPreferenceAuthority {
    facts: PushQueuedAuthorityFacts,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl QueuedPushPreferenceAuthority {
    pub fn new(
        facts: PushQueuedAuthorityFacts,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        if !valid_queued_fact(&facts.assignment_id)
            || !valid_queued_fact(&facts.role)
            || !valid_queued_fact(&facts.permission)
            || facts
                .branch_id
                .as_deref()
                .is_some_and(|value| !valid_queued_fact(value))
            || facts
                .department_id
                .as_deref()
                .is_some_and(|value| !valid_queued_fact(value))
        {
            return Err(preference_authority_configuration_invalid());
        }
        Ok(Self { facts, clock })
    }

    /// System-clock form for composition without its own clock port.
    pub fn with_system_clock(facts: PushQueuedAuthorityFacts) -> Result<Self, BusinessError> {
        Self::new(facts, Arc::new(SystemPushClock))
    }

    fn facts_valid(&self) -> bool {
        valid_queued_fact(&self.facts.assignment_id)
            && valid_queued_fact(&self.facts.role)
            && valid_queued_fact(&self.facts.permission)
    }
}

impl PushPreferenceAuthorityPort for QueuedPushPreferenceAuthority {
    fn require_current<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a PushActor,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            if actor.company_id.is_empty() || actor.user_id.is_empty() || !self.facts_valid() {
                return Err(unavailable().into());
            }
            let authority = actor
                .session_id
                .as_deref()
                .map(|session_id| QueuedWorkAuthority {
                    session_id,
                    revision: self.facts.revision,
                    assignment_version: self.facts.assignment_version,
                });
            let input = QueuedPermissionAuthority {
                assignment_id: &self.facts.assignment_id,
                user_id: &actor.user_id,
                role: &self.facts.role,
                permission: &self.facts.permission,
                queued_assignment_version: self.facts.queued_assignment_version,
                company_id: &actor.company_id,
                branch_id: self.facts.branch_id.as_deref(),
                department_id: self.facts.department_id.as_deref(),
                authority,
            };
            match require_queued_permission_authority(connection, &input, self.clock.now().get())
                .await
            {
                Ok(_) => Ok(()),
                Err(PgTransactionError::Business(error)) => Err(error.into()),
                Err(PgTransactionError::Persistence(_)) => Err(unavailable().into()),
            }
        })
    }
}

/// Adapts the resolved actor + witness port to the retained preferences
/// authority the preferences adapter consumes.
struct ActorPreferenceAuthority {
    actor: PushActor,
    witness: Arc<dyn PushPreferenceAuthorityPort>,
}

impl CurrentPushPreferenceAuthority for ActorPreferenceAuthority {
    fn company_id(&self) -> &str {
        &self.actor.company_id
    }
    fn user_id(&self) -> &str {
        &self.actor.user_id
    }
    async fn require_current(
        &self,
        connection: &mut PgConnection,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        self.witness.require_current(connection, &self.actor).await
    }
}

/// Owner-local push-session backend. Compose with [`Self::new`] and real
/// ports, or [`Self::fail_closed`] until the lead wires the Holding pool.
pub struct LocalPushSessionBackend {
    pool: Option<DatabasePool>,
    actors: Arc<dyn PushActorPort>,
    landing: Arc<dyn PushLandingPort>,
    seal: Option<Arc<dyn PushSealPort>>,
    witness: Arc<dyn PushPreferenceAuthorityPort>,
    clock: Arc<dyn Clock + Send + Sync>,
    ids: Arc<dyn PushIdPort>,
}

impl LocalPushSessionBackend {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        pool: DatabasePool,
        actors: Arc<dyn PushActorPort>,
        landing: Arc<dyn PushLandingPort>,
        seal: Option<Arc<dyn PushSealPort>>,
        witness: Arc<dyn PushPreferenceAuthorityPort>,
        clock: Arc<dyn Clock + Send + Sync>,
        ids: Arc<dyn PushIdPort>,
    ) -> Self {
        Self {
            pool: Some(pool),
            actors,
            landing,
            seal,
            witness,
            clock,
            ids,
        }
    }

    /// No pool, no seal, fail-closed ports: register is `PUSH_DISABLED`,
    /// device removal is the TS unconfigured no-op, and every stateful
    /// path fails closed before touching any row.
    pub fn fail_closed() -> Self {
        Self {
            pool: None,
            actors: Arc::new(UnavailablePushActorPort),
            landing: Arc::new(UnavailablePushLandingPort),
            seal: None,
            witness: Arc::new(UnavailablePushPreferenceAuthority),
            clock: Arc::new(SystemPushClock),
            ids: Arc::new(AtomicPushIdPort::default()),
        }
    }

    fn seal_configured(&self) -> bool {
        self.seal.as_ref().is_some_and(|seal| seal.configured())
    }

    fn ports(&self, host: &str) -> LocalPushSessionPorts {
        LocalPushSessionPorts {
            seal: self.seal.clone(),
            host: host.to_owned(),
        }
    }

    fn require_pool(&self) -> Result<DatabasePool, BusinessError> {
        self.pool.clone().ok_or_else(unavailable)
    }

    async fn resolve_actor(
        &self,
        headers: &HeaderMap,
        host: &str,
        holding_slug: &str,
    ) -> Result<PushActor, BusinessError> {
        let actor = self.actors.work_actor(headers, host, holding_slug).await?;
        if actor.company_id.is_empty() || actor.user_id.is_empty() {
            return Err(unauthenticated());
        }
        if let Some(holding_company) = self.actors.holding_company_id(holding_slug).await?
            && holding_company != actor.company_id
        {
            return Err(company_forbidden());
        }
        Ok(actor)
    }
}

impl PushSessionHttpBackend for LocalPushSessionBackend {
    fn register<'a>(
        &'a self,
        request: PushSessionRegisterRequest<'a>,
    ) -> PushSessionHttpFuture<'a, RegisterPushReceipt> {
        Box::pin(async move {
            if !self.seal_configured() {
                return Err(push_disabled());
            }
            let actor = self
                .resolve_actor(request.headers, request.host, request.holding_slug)
                .await?;
            let landing = self
                .landing
                .inbox_path_for_register(
                    request.headers,
                    request.host,
                    request.holding_slug,
                    &actor,
                    request.front_company_slug,
                )
                .await?;
            if !valid_landing(&landing) {
                return Err(landing_invalid());
            }
            let pool = self.require_pool()?;
            let origin = unique_header(request.headers, header::ORIGIN)?
                .unwrap_or_default()
                .to_owned();
            let ports = self.ports(request.host);
            let raw = request.subscription.clone();
            let now = self.clock.now().get();
            let id = self.ids.next_id();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let raw = raw.clone();
                    let actor = actor.clone();
                    let ports = ports.clone();
                    let origin = origin.clone();
                    let landing = landing.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        let mut unit = PgPushSessionUnit::new(connection);
                        register_push(
                            &mut unit,
                            &ports,
                            RegisterPush {
                                actor: &actor,
                                origin: &origin,
                                inbox_path: &landing,
                                raw: &raw,
                                now,
                                new_id: &id,
                            },
                        )
                            .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn remove_device<'a>(
        &'a self,
        request: PushSessionRemoveDeviceRequest<'a>,
    ) -> PushSessionHttpFuture<'a, RemovePushReceipt> {
        Box::pin(async move {
            if !self.seal_configured() {
                return Ok(RemovePushReceipt { removed: true });
            }
            let actor = self
                .resolve_actor(request.headers, request.host, request.holding_slug)
                .await?;
            let pool = self.require_pool()?;
            let ports = self.ports(request.host);
            let endpoint = request.endpoint.cloned();
            let now = self.clock.now().get();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let ports = ports.clone();
                    let endpoint = endpoint.clone();
                    Box::pin(async move {
                        let mut unit = PgPushSessionUnit::new(connection);
                        remove_push_device(&mut unit, &ports, &actor, endpoint.as_ref(), now).await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn remove_current_session<'a>(
        &'a self,
        request: PushSessionCurrentRequest<'a>,
    ) -> PushSessionHttpFuture<'a, RemovePushReceipt> {
        Box::pin(async move {
            // Origin then auth precedence is owned by the application
            // cleanup; keep the same order before any pool use so an
            // unwired pool cannot mask 403/401 (or the missing-table
            // no-op decision the unit makes).
            if request.origin != Some(request.expected_origin) {
                return Err(origin_forbidden());
            }
            let session = self
                .actors
                .current_session(request.headers, request.host, request.holding_slug)
                .await?;
            if session
                .as_ref()
                .is_none_or(|(user, sid)| user.is_empty() || sid.is_empty())
            {
                return Err(unauthenticated());
            }
            let pool = self.require_pool()?;
            let origin = request.origin.map(str::to_owned);
            let expected = request.expected_origin.to_owned();
            let now = self.clock.now().get();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let origin = origin.clone();
                    let expected = expected.clone();
                    let session = session.clone();
                    Box::pin(async move {
                        let mut unit = PgPushSessionUnit::new(connection);
                        remove_current_push_session(
                            &mut unit,
                            origin.as_deref(),
                            &expected,
                            session
                                .as_ref()
                                .map(|(user, sid)| (user.as_str(), sid.as_str())),
                            now,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn preferences<'a>(
        &'a self,
        request: PushSessionPreferencesRequest<'a>,
    ) -> PushSessionHttpFuture<'a, SavePushPreferencesReceipt> {
        Box::pin(async move {
            // A session-backed actor port supplies the queued facts it
            // verified for this request; the witness then re-checks those
            // exact facts on the unit connection. Ports without a combined
            // resolution keep the configured static witness.
            let (actor, witness): (PushActor, Arc<dyn PushPreferenceAuthorityPort>) = match self
                .actors
                .resolved_actor(request.headers, request.host, request.holding_slug)
                .await?
            {
                Some(resolved) => {
                    if resolved.actor.company_id.is_empty() || resolved.actor.user_id.is_empty() {
                        return Err(unauthenticated());
                    }
                    if let Some(holding_company) =
                        self.actors.holding_company_id(request.holding_slug).await?
                        && holding_company != resolved.actor.company_id
                    {
                        return Err(company_forbidden());
                    }
                    let witness: Arc<dyn PushPreferenceAuthorityPort> = Arc::new(
                        QueuedPushPreferenceAuthority::new(resolved.queued, self.clock.clone())?,
                    );
                    (resolved.actor, witness)
                }
                None => (
                    self.resolve_actor(request.headers, request.host, request.holding_slug)
                        .await?,
                    self.witness.clone(),
                ),
            };
            let preferences = request.preferences.to_value_lossy();
            let input = parse_push_preferences(&preferences)?;
            let pool = self.require_pool()?;
            let authority = ActorPreferenceAuthority { actor, witness };
            let now = self.clock.now().get();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let authority = ActorPreferenceAuthority {
                        actor: authority.actor.clone(),
                        witness: authority.witness.clone(),
                    };
                    let input = input.clone();
                    Box::pin(async move {
                        lock_push_preference_sources(connection).await?;
                        let retained =
                            save_push_preferences(connection, &authority, &input, now).await?;
                        retained.require_current(connection, &authority).await?;
                        Ok(SavePushPreferencesReceipt { saved: true })
                    })
                })
                .await
                .map_err(business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::push_session::{
        EndpointOwner, PushSessionUnit, StoredSubscription, remove_current_push_session,
    };
    use crate::domain::web_push_codec::{JsString, RawJson};
    use serde_json::json;
    use std::cell::RefCell;

    struct FakeActors {
        actor: PushActor,
        holding_company: Option<String>,
        session: Option<(String, String)>,
    }

    impl PushActorPort for FakeActors {
        fn work_actor<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _holding_slug: &'a str,
        ) -> PushSessionHttpFuture<'a, PushActor> {
            Box::pin(async move { Ok(self.actor.clone()) })
        }
        fn current_session<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _holding_slug: &'a str,
        ) -> PushSessionHttpFuture<'a, Option<(String, String)>> {
            Box::pin(async move { Ok(self.session.clone()) })
        }
        fn holding_company_id<'a>(
            &'a self,
            _holding_slug: &'a str,
        ) -> PushSessionHttpFuture<'a, Option<String>> {
            Box::pin(async move { Ok(self.holding_company.clone()) })
        }
    }

    struct FakeSeal {
        configured: bool,
    }

    impl PushSealPort for FakeSeal {
        fn configured(&self) -> bool {
            self.configured
        }
        fn seal(&self, subscription: &PushSubscriptionInput) -> Result<String, BusinessError> {
            Ok(format!("sealed:{}", subscription.endpoint))
        }
    }

    struct FixedClock(i64);

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    struct FixedIds;
    impl PushIdPort for FixedIds {
        fn next_id(&self) -> String {
            "sub-1".into()
        }
    }

    fn actor(company: &str) -> PushActor {
        PushActor {
            company_id: company.into(),
            user_id: "user-1".into(),
            session_id: Some("session-1".into()),
        }
    }

    fn fake_backend(
        actors: Arc<dyn PushActorPort>,
        seal: Option<Arc<dyn PushSealPort>>,
    ) -> LocalPushSessionBackend {
        LocalPushSessionBackend {
            pool: None,
            actors,
            landing: Arc::new(
                StaticPushLandingPort::new("/holdings/acme/inbox?tab=updates").unwrap(),
            ),
            seal,
            witness: Arc::new(UnavailablePushPreferenceAuthority),
            clock: Arc::new(FixedClock(10)),
            ids: Arc::new(FixedIds),
        }
    }

    fn ok_actors() -> Arc<FakeActors> {
        Arc::new(FakeActors {
            actor: actor("company-1"),
            holding_company: Some("company-1".into()),
            session: Some(("user-1".into(), "session-1".into())),
        })
    }

    fn valid_subscription() -> RawJson {
        RawJson::from_value(&json!({
            "endpoint": "https://fcm.googleapis.com/fcm/send/test-token",
            "keys": {
                "p256dh": format!("{}AQE", "AQEB".repeat(21)),
                "auth": format!("{}Ag", "AgIC".repeat(5))
            }
        }))
    }

    #[tokio::test]
    async fn disabled_seal_fails_register_and_noops_remove_device() {
        let backend = LocalPushSessionBackend::fail_closed();
        let headers = HeaderMap::default();
        let subscription = valid_subscription();
        let error = backend
            .register(PushSessionRegisterRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                subscription: &subscription,
                front_company_slug: None,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "PUSH_DISABLED");
        assert_eq!(error.kind, FailureKind::Unavailable);

        let receipt = backend
            .remove_device(PushSessionRemoveDeviceRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                endpoint: None,
            })
            .await
            .unwrap();
        assert!(receipt.removed);
    }

    #[tokio::test]
    async fn fail_closed_actor_default_blocks_register_before_pool() {
        let backend = fake_backend(
            Arc::new(UnavailablePushActorPort),
            Some(Arc::new(FakeSeal { configured: true })),
        );
        let headers = HeaderMap::default();
        let subscription = valid_subscription();
        let error = backend
            .register(PushSessionRegisterRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                subscription: &subscription,
                front_company_slug: None,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_PUSH_SESSION_UNAVAILABLE");
    }

    #[tokio::test]
    async fn cross_company_actor_is_rejected_before_pool() {
        let actors: Arc<dyn PushActorPort> = Arc::new(FakeActors {
            actor: actor("company-2"),
            holding_company: Some("company-1".into()),
            session: None,
        });
        let backend = fake_backend(actors, Some(Arc::new(FakeSeal { configured: true })));
        let headers = HeaderMap::default();
        let subscription = valid_subscription();
        let error = backend
            .register(PushSessionRegisterRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                subscription: &subscription,
                front_company_slug: None,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "PUSH_COMPANY_FORBIDDEN");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn preferences_parse_error_and_unwired_pool_fail_before_db() {
        let backend = fake_backend(ok_actors(), Some(Arc::new(FakeSeal { configured: true })));
        let headers = HeaderMap::default();
        let invalid = RawJson::from_value(&json!({"work": true}));
        let error = backend
            .preferences(PushSessionPreferencesRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                preferences: &invalid,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "INVALID_PUSH_PREFERENCES");

        let valid = RawJson::from_value(&json!({
            "work": true, "mention": false, "system": true, "calendar": false,
            "notice": true, "quietStartMinute": null, "quietEndMinute": null
        }));
        let error = backend
            .preferences(PushSessionPreferencesRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                preferences: &valid,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_PUSH_SESSION_UNAVAILABLE");
    }

    #[tokio::test]
    async fn current_session_origin_then_auth_precede_pool() {
        let backend = fake_backend(ok_actors(), Some(Arc::new(FakeSeal { configured: true })));
        let headers = HeaderMap::default();
        let error = backend
            .remove_current_session(PushSessionCurrentRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                origin: Some("https://evil.test"),
                expected_origin: "https://acme.example.test",
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "ORIGIN_FORBIDDEN");

        let no_session: Arc<dyn PushActorPort> = Arc::new(FakeActors {
            actor: actor("company-1"),
            holding_company: None,
            session: None,
        });
        let backend = fake_backend(no_session, Some(Arc::new(FakeSeal { configured: true })));
        let error = backend
            .remove_current_session(PushSessionCurrentRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                origin: Some("https://acme.example.test"),
                expected_origin: "https://acme.example.test",
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
    }

    #[derive(Default)]
    struct FakeUnit {
        calls: RefCell<Vec<String>>,
        table: bool,
        stored_sealed: RefCell<Option<String>>,
    }

    impl FakeUnit {
        fn record(&self, call: String) {
            self.calls.borrow_mut().push(call);
        }
    }

    impl PushSessionUnit for FakeUnit {
        type Error = BusinessError;
        async fn endpoint_owner(
            &mut self,
            _company: &str,
            _hash: &str,
        ) -> Result<Option<EndpointOwner>, BusinessError> {
            Ok(None)
        }
        async fn remove_previous_jobs(&mut self, _id: &str) -> Result<(), BusinessError> {
            Ok(())
        }
        async fn remove_previous_subscription(&mut self, _id: &str) -> Result<(), BusinessError> {
            Ok(())
        }
        async fn disable_owner(
            &mut self,
            _now: i64,
            _company: &str,
            _user: &str,
        ) -> Result<(), BusinessError> {
            Ok(())
        }
        async fn enable_preferences(
            &mut self,
            _company: &str,
            _user: &str,
            _now: i64,
        ) -> Result<(), BusinessError> {
            Ok(())
        }
        async fn store_subscription(
            &mut self,
            stored: &StoredSubscription,
        ) -> Result<(), BusinessError> {
            *self.stored_sealed.borrow_mut() = Some(stored.sealed_subscription.clone());
            self.record(format!("store:{}", stored.inbox_path));
            Ok(())
        }
        async fn remove_endpoint(
            &mut self,
            _company: &str,
            _user: &str,
            _session: &str,
            _hash: &str,
        ) -> Result<(), BusinessError> {
            Ok(())
        }
        async fn remove_session_devices(
            &mut self,
            _company: &str,
            _user: &str,
            _session: &str,
        ) -> Result<(), BusinessError> {
            Ok(())
        }
        async fn subscription_table_exists(&mut self) -> Result<bool, BusinessError> {
            self.record("table".into());
            Ok(self.table)
        }
        async fn revoke_session_devices(
            &mut self,
            _user: &str,
            _session: &str,
        ) -> Result<Vec<String>, BusinessError> {
            self.record("revoke".into());
            Ok(vec![])
        }
    }

    #[tokio::test]
    async fn seal_wiring_stores_sealed_subscription_on_unit() {
        let ports = LocalPushSessionPorts {
            seal: Some(Arc::new(FakeSeal { configured: true })),
            host: "acme.example.test".into(),
        };
        assert!(ports.configured().await);
        assert!(ports.allowed_origin("https://acme.example.test").await);
        assert!(!ports.allowed_origin("https://evil.test").await);

        let mut unit = FakeUnit::default();
        let receipt = register_push(
            &mut unit,
            &ports,
            RegisterPush {
                actor: &actor("company-1"),
                origin: "https://acme.example.test",
                inbox_path: "/holdings/acme/inbox?tab=updates",
                raw: &valid_subscription(),
                now: 10,
                new_id: "sub-1",
            },
        )
        .await
        .unwrap();
        assert!(receipt.enabled);
        assert_eq!(
            unit.stored_sealed.borrow().as_deref(),
            Some("sealed:https://fcm.googleapis.com/fcm/send/test-token")
        );
        assert_eq!(
            unit.calls.borrow().as_slice(),
            ["store:/holdings/acme/inbox?tab=updates"]
        );
    }

    #[tokio::test]
    async fn missing_subscription_table_is_noop_through_cleanup() {
        // The unit (PgPushSessionUnit.subscription_table_exists) makes the
        // missing-table decision; the backend delegates to this cleanup.
        let mut unit = FakeUnit::default();
        let receipt = remove_current_push_session(
            &mut unit,
            Some("https://acme.example.test"),
            "https://acme.example.test",
            Some(("user-1", "session-1")),
            10,
        )
        .await
        .unwrap();
        assert!(receipt.removed);
        assert_eq!(unit.calls.borrow().as_slice(), ["table"]);
    }

    #[test]
    fn static_landing_requires_local_absolute_path() {
        assert!(StaticPushLandingPort::new("/holdings/acme/inbox?tab=updates").is_ok());
        assert!(StaticPushLandingPort::new("https://evil.test/inbox").is_err());
        assert!(StaticPushLandingPort::new("inbox").is_err());
        assert!(StaticPushLandingPort::new("").is_err());
    }

    struct FakeFrontCompany {
        brand: Option<PushFrontCompany>,
    }

    impl PushFrontCompanyPort for FakeFrontCompany {
        fn front_company<'a>(
            &'a self,
            _holding_slug: &'a str,
            _front_company_slug: &'a str,
        ) -> PushSessionHttpFuture<'a, Option<PushFrontCompany>> {
            Box::pin(async move { Ok(self.brand.clone()) })
        }
    }

    fn route_landing(
        company_address_routing: bool,
        front_company: Arc<dyn PushFrontCompanyPort>,
    ) -> RoutePushLandingPort {
        RoutePushLandingPort::new(
            &[
                "acme.example.test".to_owned(),
                "pms.example.test".to_owned(),
            ],
            &["acme".to_owned()],
            &[
                ("front.example.test".to_owned(), PushFrontApp::Pms),
                ("pms.example.test".to_owned(), PushFrontApp::Pms),
            ],
            company_address_routing,
            front_company,
        )
        .unwrap()
    }

    fn front_brand() -> Arc<FakeFrontCompany> {
        Arc::new(FakeFrontCompany {
            brand: Some(PushFrontCompany {
                company_id: "company-1".into(),
                company_slug: "riverside".into(),
            }),
        })
    }

    #[tokio::test]
    async fn route_landing_plain_and_holding_host_forms() {
        let headers = HeaderMap::default();
        let port = route_landing(false, Arc::new(UnavailablePushFrontCompanyPort));
        let plain = port
            .inbox_path(&headers, "work.example.test", "acme", &actor("company-1"))
            .await
            .unwrap();
        assert_eq!(plain, "/holdings/acme/inbox?tab=updates");
        // The Front slug is read only on a Front host.
        let plain = port
            .inbox_path_for_register(
                &headers,
                "work.example.test",
                "acme",
                &actor("company-1"),
                Some("bad slug!"),
            )
            .await
            .unwrap();
        assert_eq!(plain, "/holdings/acme/inbox?tab=updates");

        let mapped = port
            .inbox_path(&headers, "acme.example.test", "acme", &actor("company-1"))
            .await
            .unwrap();
        assert_eq!(mapped, "/apps/inbox?tab=updates&company=company-1");
        // Unregistered path slug has no origin: the plain path stays.
        let plain = port
            .inbox_path(
                &headers,
                "acme.example.test",
                "northstar",
                &actor("company-1"),
            )
            .await
            .unwrap();
        assert_eq!(plain, "/holdings/northstar/inbox?tab=updates");

        let addressed = route_landing(true, Arc::new(UnavailablePushFrontCompanyPort));
        let mapped = addressed
            .inbox_path(&headers, "acme.example.test", "acme", &actor("company-1"))
            .await
            .unwrap();
        assert_eq!(mapped, "/company-1/apps/inbox?tab=updates");
    }

    #[tokio::test]
    async fn route_landing_front_host_forms() {
        let headers = HeaderMap::default();
        let port = route_landing(false, front_brand());
        let front = port
            .inbox_path_for_register(
                &headers,
                "front.example.test",
                "acme",
                &actor("company-1"),
                Some("riverside"),
            )
            .await
            .unwrap();
        assert_eq!(front, "/acme/riverside/holding/notifications");

        // Front host that is also a Holding host maps through the
        // Holding-front URL form.
        let mapped = port
            .inbox_path_for_register(
                &headers,
                "pms.example.test",
                "acme",
                &actor("company-1"),
                Some("riverside"),
            )
            .await
            .unwrap();
        assert_eq!(mapped, "/pms/notifications?company=riverside");

        let addressed = route_landing(true, front_brand());
        let mapped = addressed
            .inbox_path_for_register(
                &headers,
                "pms.example.test",
                "acme",
                &actor("company-1"),
                Some("riverside"),
            )
            .await
            .unwrap();
        assert_eq!(mapped, "/riverside/pms/notifications");

        let branched = route_landing(false, front_brand())
            .with_scope(PushLandingScope::Branch {
                branch_slug: "main".into(),
            })
            .unwrap();
        let front = branched
            .inbox_path_for_register(
                &headers,
                "front.example.test",
                "acme",
                &actor("company-1"),
                Some("riverside"),
            )
            .await
            .unwrap();
        assert_eq!(front, "/acme/riverside/branches/main/notifications");
        let mapped = branched
            .inbox_path_for_register(
                &headers,
                "pms.example.test",
                "acme",
                &actor("company-1"),
                Some("riverside"),
            )
            .await
            .unwrap();
        assert_eq!(mapped, "/main/pms/notifications");
    }

    #[tokio::test]
    async fn route_landing_front_host_failures_fail_closed() {
        let headers = HeaderMap::default();
        let port = route_landing(false, front_brand());
        // Missing or malformed frontCompanySlug is the TS 422 gate.
        for slug in [None, Some(""), Some("bad slug"), Some("bad/slug")] {
            let error = port
                .inbox_path_for_register(
                    &headers,
                    "front.example.test",
                    "acme",
                    &actor("company-1"),
                    slug,
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, "INVALID_FRONT_COMPANY", "{slug:?}");
        }
        // The plain inbox_path form carries no Front slug at all.
        let error = port
            .inbox_path(&headers, "front.example.test", "acme", &actor("company-1"))
            .await
            .unwrap_err();
        assert_eq!(error.code, "INVALID_FRONT_COMPANY");

        // Unknown brand, foreign brand and the unavailable resolver all
        // read as the TS 403.
        let missing = route_landing(false, Arc::new(FakeFrontCompany { brand: None }));
        let foreign = route_landing(
            false,
            Arc::new(FakeFrontCompany {
                brand: Some(PushFrontCompany {
                    company_id: "company-2".into(),
                    company_slug: "riverside".into(),
                }),
            }),
        );
        let unwired = route_landing(false, Arc::new(UnavailablePushFrontCompanyPort));
        for candidate in [&missing, &foreign, &unwired] {
            let error = candidate
                .inbox_path_for_register(
                    &headers,
                    "front.example.test",
                    "acme",
                    &actor("company-1"),
                    Some("riverside"),
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, "FRONT_COMPANY_FORBIDDEN");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
    }

    #[test]
    fn route_landing_rejects_invalid_configuration() {
        let duplicate = RoutePushLandingPort::new(
            &[
                "acme.example.test".to_owned(),
                "acme.example.test".to_owned(),
            ],
            &["acme".to_owned()],
            &[],
            false,
            Arc::new(UnavailablePushFrontCompanyPort),
        )
        .err()
        .unwrap();
        assert_eq!(duplicate.code, "PUSH_LANDING_CONFIGURATION_INVALID");
        let bad_scope = route_landing(false, Arc::new(UnavailablePushFrontCompanyPort))
            .with_scope(PushLandingScope::Branch {
                branch_slug: "bad/slug".into(),
            })
            .err()
            .unwrap();
        assert_eq!(bad_scope.code, "PUSH_LANDING_CONFIGURATION_INVALID");
    }

    fn queued_facts() -> PushQueuedAuthorityFacts {
        PushQueuedAuthorityFacts {
            assignment_id: "assignment-1".into(),
            role: "manager".into(),
            permission: "collaboration.push.preferences".into(),
            queued_assignment_version: Some(2),
            branch_id: None,
            department_id: None,
            revision: 3,
            assignment_version: 2,
        }
    }

    #[test]
    fn queued_preference_authority_rejects_incomplete_facts() {
        for facts in [
            PushQueuedAuthorityFacts {
                assignment_id: String::new(),
                ..queued_facts()
            },
            PushQueuedAuthorityFacts {
                role: String::new(),
                ..queued_facts()
            },
            PushQueuedAuthorityFacts {
                permission: String::new(),
                ..queued_facts()
            },
            PushQueuedAuthorityFacts {
                branch_id: Some(String::new()),
                ..queued_facts()
            },
        ] {
            let error = QueuedPushPreferenceAuthority::with_system_clock(facts)
                .err()
                .unwrap();
            assert_eq!(
                error.code,
                "PUSH_PREFERENCE_AUTHORITY_CONFIGURATION_INVALID"
            );
        }
        assert!(QueuedPushPreferenceAuthority::with_system_clock(queued_facts()).is_ok());
    }

    #[test]
    fn queued_fact_bound_counts_unicode_scalars() {
        assert!(valid_queued_fact(&"é".repeat(256)));
        assert!(!valid_queued_fact(&"é".repeat(257)));
        assert!(!valid_queued_fact(""));
    }

    #[tokio::test]
    async fn unavailable_actor_port_supplies_no_combined_resolution() {
        let port = UnavailablePushActorPort;
        assert!(
            port.resolved_actor(&HeaderMap::new(), "acme.example.test", "acme")
                .await
                .unwrap()
                .is_none()
        );
    }

    struct ResolvedFakeActors {
        actor: PushActor,
        queued: PushQueuedAuthorityFacts,
    }

    impl PushActorPort for ResolvedFakeActors {
        fn work_actor<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _holding_slug: &'a str,
        ) -> PushSessionHttpFuture<'a, PushActor> {
            Box::pin(async move { Ok(self.actor.clone()) })
        }

        fn resolved_actor<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _host: &'a str,
            _holding_slug: &'a str,
        ) -> PushSessionHttpFuture<'a, Option<ResolvedPushActor>> {
            Box::pin(async move {
                Ok(Some(ResolvedPushActor {
                    actor: self.actor.clone(),
                    queued: self.queued.clone(),
                }))
            })
        }
    }

    fn valid_preferences_body() -> RawJson {
        RawJson::from_value(&json!({
            "work": true, "mention": false, "system": true, "calendar": false,
            "notice": true, "quietStartMinute": null, "quietEndMinute": null
        }))
    }

    #[tokio::test]
    async fn preferences_resolved_invalid_queued_facts_fail_before_pool_despite_static_unavailable(
    ) {
        let backend = fake_backend(
            Arc::new(ResolvedFakeActors {
                actor: actor("company-1"),
                queued: PushQueuedAuthorityFacts {
                    assignment_id: String::new(),
                    ..queued_facts()
                },
            }),
            Some(Arc::new(FakeSeal { configured: true })),
        );
        let headers = HeaderMap::default();
        let preferences = valid_preferences_body();
        let error = backend
            .preferences(PushSessionPreferencesRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                preferences: &preferences,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "PUSH_PREFERENCE_AUTHORITY_CONFIGURATION_INVALID");
    }

    #[tokio::test]
    async fn preferences_resolved_valid_queued_facts_reach_pool_gate() {
        let backend = fake_backend(
            Arc::new(ResolvedFakeActors {
                actor: actor("company-1"),
                queued: queued_facts(),
            }),
            Some(Arc::new(FakeSeal { configured: true })),
        );
        let headers = HeaderMap::default();
        let preferences = valid_preferences_body();
        let error = backend
            .preferences(PushSessionPreferencesRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                preferences: &preferences,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "NATIVE_PUSH_SESSION_UNAVAILABLE");
    }

    #[tokio::test]
    async fn preferences_resolved_empty_actor_is_unauthenticated_before_witness() {
        let backend = fake_backend(
            Arc::new(ResolvedFakeActors {
                actor: PushActor {
                    company_id: String::new(),
                    user_id: "user-1".into(),
                    session_id: Some("session-1".into()),
                },
                queued: PushQueuedAuthorityFacts {
                    assignment_id: String::new(),
                    ..queued_facts()
                },
            }),
            Some(Arc::new(FakeSeal { configured: true })),
        );
        let headers = HeaderMap::default();
        let preferences = valid_preferences_body();
        let error = backend
            .preferences(PushSessionPreferencesRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                preferences: &preferences,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }

    #[cfg(feature = "push-provider")]
    #[test]
    fn provider_seal_wiring_uses_data_key_helpers() {
        let data_key = format!("{}CQk", "CQkJ".repeat(10));
        let seal = ProviderPushSealPort::new(&data_key).unwrap();
        assert!(seal.configured());
        let sealed = seal
            .seal(&PushSubscriptionInput {
                endpoint: JsString::from_text("https://fcm.googleapis.com/fcm/send/test-token"),
                p256dh: format!("{}AQE", "AQEB".repeat(21)),
                auth: format!("{}Ag", "AgIC".repeat(5)),
            })
            .unwrap();
        assert!(!sealed.contains("fcm.googleapis.com"));
        assert!(ProviderPushSealPort::new("short").is_err());
    }
}
