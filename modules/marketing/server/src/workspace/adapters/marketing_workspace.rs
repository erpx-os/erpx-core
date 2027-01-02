//! Production owner backend for the exact-path `GET .../marketing`
//! workspace branch ([`MarketingWorkspaceHttpBackend`]).
//!
//! Assembly mirrors the retained TypeScript route: `marketingWorkspace`
//! merges the purchase envelope (`purchase`, `canWrite`, `costHistory`)
//! over `application.workspace()` — assets, candidates, branches,
//! campaign summary, campaign ledger, `canLinkCost` + finance cost
//! sources, per-form readiness and approved content publications. The
//! owner slices (assets, candidates) run through the existing
//! use cases on the caller's serializable unit; branches, campaign
//! summary/ledger, finance cost sources, Files form readiness and
//! attachment publications are cross-owner reads bound by composition
//! behind [`MarketingWorkspacePorts`], and the purchase envelope stays
//! a composition duty behind the same port. Every port defaults to
//! fail-closed, so an unbound slice fails the read instead of
//! returning a partial workspace. Session/actor resolution likewise
//! stays behind [`MarketingWorkspaceActorResolver`]; this backend
//! mints no actor and opens no second unit beyond its own
//! serializable read unit over the Holding pool.
use crate::lead_candidates::adapters::lead_candidate::PgMarketingLead;
use crate::lead_candidates::adapters::lead_candidate_use_cases::{
    MarketingLeadRepository, asset_profiles, lead_candidates,
};
use crate::workspace::adapters::marketing_route_http::{
    MarketingWorkspaceHttpBackend, MarketingWorkspaceHttpFuture, MarketingWorkspaceHttpRequest,
    MarketingWorkspaceHttpResponse,
};
use crate::lead_candidates::domain::lead_candidate::{MarketingLeadActor, source_invalid};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, header};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, RecordId,
    TimestampMillis,
};
use serde_json::{Map, Value, json};
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

fn port_unbound() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_WORKSPACE_PORT_UNBOUND",
        "A required Marketing workspace source is not mounted for this workspace.",
    )
}

fn actor_unbound() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_WORKSPACE_ACTOR_UNBOUND",
        "The current Marketing workspace actor is unavailable.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_WORKSPACE_UNAVAILABLE",
        "The Marketing workspace is unavailable.",
    )
}

/// Composition purchase envelope merged over the workspace exactly as
/// `marketing.ts` does when purchase enforcement is present: the
/// `purchase` flags object, `canWrite` and the finance `costHistory`
/// flag. `None` from the port means no envelope fields, mirroring the
/// disabled-enforcement route.
#[derive(Clone, Debug)]
pub struct MarketingPurchaseEnvelope {
    pub purchase: Value,
    pub can_write: bool,
    pub cost_history: Value,
}

/// Cross-owner workspace slices. Composition binds each method to its
/// owner read (native read plans, lane-40, the campaign ledger
/// statement, Finance expense sources, Files readiness/attachments)
/// on the caller's connection. Defaults fail closed; a slice a
/// composition does not bind fails the whole workspace read.
pub trait MarketingWorkspacePorts: Send + Sync {
    fn branches<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        let _ = (actor, c);
        Box::pin(async { Err(port_unbound().into()) })
    }

    fn campaign_summary<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        let _ = (actor, c);
        Box::pin(async { Err(port_unbound().into()) })
    }

    fn campaigns<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        let _ = (actor, c);
        Box::pin(async { Err(port_unbound().into()) })
    }

    /// Finance expense sources. Only called when `canLinkCost` holds.
    fn cost_sources<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        let _ = (actor, c);
        Box::pin(async { Err(port_unbound().into()) })
    }

    /// Files form readiness for one serialized form configuration.
    /// Must return an object; it is merged as `{id, ...readiness}`.
    fn form_readiness<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
        configuration_json: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError> {
        let _ = (actor, c, configuration_json);
        Box::pin(async { Err(port_unbound().into()) })
    }

    /// Attachment publications for one active content asset. The
    /// assembler keeps only `state == "approved"` items, as the
    /// retained application does.
    fn publications<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
        asset_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        let _ = (actor, c, asset_id);
        Box::pin(async { Err(port_unbound().into()) })
    }

    fn purchase_envelope<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Option<MarketingPurchaseEnvelope>, BusinessError> {
        let _ = (actor, c);
        Box::pin(async { Err(port_unbound().into()) })
    }

    /// Mirrors the retained `attachmentsV2Readable()` gate.
    fn publications_readable(&self) -> bool {
        false
    }
}

/// Fail-closed default ports: every required slice is unbound.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnboundWorkspacePorts;

impl MarketingWorkspacePorts for UnboundWorkspacePorts {}

pub type MarketingWorkspaceActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<MarketingLeadActor, BusinessError>> + Send + 'a>>;

/// Account session resolution stays composition-owned (the PDA
/// authorizer resolves the current WorkContext from the request
/// proof/headers). This port turns that resolution into the owner
/// actor; it never mints a session itself.
pub trait MarketingWorkspaceActorResolver: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        now: TimestampMillis,
    ) -> MarketingWorkspaceActorFuture<'a>;
}

/// Fail-closed default resolver.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnboundWorkspaceActorResolver;

impl MarketingWorkspaceActorResolver for UnboundWorkspaceActorResolver {
    fn resolve<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
        _now: TimestampMillis,
    ) -> MarketingWorkspaceActorFuture<'a> {
        Box::pin(async { Err(actor_unbound()) })
    }
}

fn actor_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_WORKSPACE_ACTOR_CONFIGURATION_INVALID",
        "The Marketing workspace actor binding is invalid.",
    )
}

const CONTEXT_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");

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

fn context_required(message: &'static str) -> BusinessError {
    BusinessError::invalid("MARKETING_CONTEXT_REQUIRED", message)
}

/// The expected selected-work pin for one command request, in owner
/// facts. Composition maps it onto the Identity
/// `ExpectedWorkSelection` when it binds the session port.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MarketingExpectedSelection {
    pub revision: i64,
    pub assignment_id: String,
    pub assignment_version: i64,
}

/// The expected selected-work pin for one command request, parsed from
/// the single work-context headers exactly as the retained composition
/// `command_context` does. Missing, duplicated, empty or out-of-range
/// values fail closed before any session resolution.
fn command_expected(headers: &HeaderMap) -> Result<MarketingExpectedSelection, BusinessError> {
    let field = |name: HeaderName, message: &'static str| -> Result<&str, BusinessError> {
        unique_header(headers, name)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| context_required(message))
    };
    let revision = field(
        CONTEXT_REVISION,
        "Use the current work revision and assignment.",
    )?
    .parse::<i64>()
    .map_err(|_| context_required("Use the current work revision."))?;
    if revision < 0 {
        return Err(context_required("Use the current work revision."));
    }
    let assignment_id = AssignmentId::new(field(
        CONTEXT_ASSIGNMENT,
        "Use the current work revision and assignment.",
    )?)?;
    let assignment_version = field(
        CONTEXT_ASSIGNMENT_VERSION,
        "Use the current assignment version.",
    )?
    .parse::<i64>()
    .map_err(|_| context_required("Use the current assignment version."))?;
    if assignment_version < 1 {
        return Err(context_required("Use the current assignment version."));
    }
    Ok(MarketingExpectedSelection {
        revision,
        assignment_id: assignment_id.as_str().to_owned(),
        assignment_version,
    })
}

/// Identity facts verified inside the authorizer unit. This is the only
/// input to [`MarketingLeadActor`] construction for the session-backed
/// resolver; nothing here is derived from request headers.
#[derive(Clone, Debug)]
pub struct MarketingActorFacts {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub role: Option<String>,
    pub revision: i64,
    pub assignment_version: i64,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub expires_at: i64,
    pub holding_id: String,
}

fn facts_valid(facts: &MarketingActorFacts) -> bool {
    !facts.user_id.is_empty()
        && !facts.company_id.is_empty()
        && !facts.assignment_id.is_empty()
        && !facts.holding_id.is_empty()
}

/// Map verified Identity facts to the owner actor, mirroring the
/// composition `marketing_actor` builder field for field. Empty
/// identity facts mint no actor.
pub fn marketing_actor_from_facts(
    facts: &MarketingActorFacts,
) -> Result<MarketingLeadActor, BusinessError> {
    if !facts_valid(facts) {
        return Err(actor_unbound());
    }
    let record_id = |value: &Option<String>| -> Result<Option<RecordId>, BusinessError> {
        value
            .as_ref()
            .map(|id| RecordId::new(id.clone()))
            .transpose()
            .map_err(|_| actor_unbound())
    };
    Ok(MarketingLeadActor {
        user_id: facts.user_id.clone(),
        company_id: facts.company_id.clone(),
        branch_id: record_id(&facts.branch_id)?,
        department_id: record_id(&facts.department_id)?,
        assignment_id: facts.assignment_id.clone(),
        role: facts.role.clone(),
        authority_revision: Some(facts.revision),
        assignment_version: Some(facts.assignment_version),
        permissions: facts.permissions.clone(),
        modules: facts.modules.clone(),
        expires_at: facts.expires_at,
    })
}

/// Session proof input for one resolution: the exact registered host,
/// the pinned Company, the raw request headers, and the command
/// selection pin (`mutation` selects the write access + expected pin).
pub struct MarketingActorIdentityRequest<'a> {
    pub host: &'a str,
    pub company_id: &'a str,
    pub headers: &'a HeaderMap,
    pub expected: Option<MarketingExpectedSelection>,
    pub mutation: bool,
}

pub type MarketingActorFactsFuture<'a> =
    Pin<Box<dyn Future<Output = Result<MarketingActorFacts, BusinessError>> + Send + 'a>>;

/// The Identity port composition binds to
/// [`SessionMarketingActorResolver`]. The production implementation
/// runs the PDA `HoldingWorkAuthorizer` over the parsed inbound
/// proof and extracts verified facts inside its transaction (the
/// lane report carries the paste-ready composition impl); tests may
/// use a fake returning fixed facts. This crate stays free of the
/// Identity session types: only verified facts cross the port.
pub trait MarketingActorIdentityPort: Send + Sync {
    fn resolve_facts<'a>(
        &'a self,
        request: MarketingActorIdentityRequest<'a>,
    ) -> MarketingActorFactsFuture<'a>;
}

/// Session-backed [`MarketingWorkspaceActorResolver`], one instance per
/// registered Holding target. The read form (`mutation: false`) serves
/// the workspace backend with no expected-selection pin; the command
/// form (`mutation: true`) serves the command backend and requires the
/// single work-context headers. A foreign host/slug, a mismatched Host
/// header, or verified facts for another Holding/Company fail closed
/// before any actor exists.
///
/// Binding map for the lead mount (one per Holding): composition
/// builds its `HoldingWorkAuthorizer` port once and mounts
/// `SessionMarketingActorResolver::new(port.clone(), &holding.host,
/// &holding.registration.slug, company.as_str(),
/// holding.registration.holding_id.as_str(), false)` for the
/// workspace backend and the same with `true` for the command
/// backend (exact PDA lines in the lane report).
pub struct SessionMarketingActorResolver<P: MarketingActorIdentityPort> {
    port: Arc<P>,
    host: String,
    holding_slug: String,
    company_id: String,
    holding_id: String,
    mutation: bool,
}

impl<P: MarketingActorIdentityPort> SessionMarketingActorResolver<P> {
    pub fn new(
        port: Arc<P>,
        host: &str,
        holding_slug: &str,
        company_id: &str,
        holding_id: &str,
        mutation: bool,
    ) -> Result<Self, BusinessError> {
        if !valid_host(host) || !valid_slug(holding_slug) {
            return Err(actor_configuration_invalid());
        }
        CompanyId::new(company_id.to_owned()).map_err(|_| actor_configuration_invalid())?;
        HoldingId::new(holding_id.to_owned()).map_err(|_| actor_configuration_invalid())?;
        Ok(Self {
            port,
            host: host.to_owned(),
            holding_slug: holding_slug.to_owned(),
            company_id: company_id.to_owned(),
            holding_id: holding_id.to_owned(),
            mutation,
        })
    }

    async fn resolve_actor(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
    ) -> Result<MarketingLeadActor, BusinessError> {
        if host != self.host || holding_slug != self.holding_slug {
            return Err(actor_unbound());
        }
        if unique_header(headers, header::HOST) != Some(host) {
            return Err(actor_unbound());
        }
        let expected = if self.mutation {
            Some(command_expected(headers)?)
        } else {
            None
        };
        let facts = self
            .port
            .resolve_facts(MarketingActorIdentityRequest {
                host,
                company_id: &self.company_id,
                headers,
                expected,
                mutation: self.mutation,
            })
            .await?;
        if facts.company_id != self.company_id || facts.holding_id != self.holding_id {
            return Err(actor_unbound());
        }
        marketing_actor_from_facts(&facts)
    }
}

impl<P: MarketingActorIdentityPort> MarketingWorkspaceActorResolver
    for SessionMarketingActorResolver<P>
{
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        _now: TimestampMillis,
    ) -> MarketingWorkspaceActorFuture<'a> {
        Box::pin(async move { self.resolve_actor(host, holding_slug, headers).await })
    }
}

/// `canLinkCost` exactly as the retained route wires it:
/// `finance.read` and `records.write` on the selected role.
pub(crate) fn can_link_cost(actor: &MarketingLeadActor) -> bool {
    actor
        .permissions
        .iter()
        .any(|value| value == "finance.read")
        && actor
            .permissions
            .iter()
            .any(|value| value == "records.write")
}

/// One `{id, ...readiness}` form-readiness entry. Readiness must be
/// an object; anything else is an invalid owner source.
pub(crate) fn form_readiness_entry(
    asset_id: &str,
    readiness: Value,
) -> Result<Value, BusinessError> {
    let readiness = readiness.as_object().ok_or_else(source_invalid)?;
    let mut entry = Map::new();
    entry.insert("id".into(), json!(asset_id));
    entry.extend(
        readiness
            .iter()
            .map(|(key, value)| (key.clone(), value.clone())),
    );
    Ok(Value::Object(entry))
}

/// Approved-only publication items, mirroring the retained filter.
pub(crate) fn approved_items(items: Vec<Value>) -> Vec<Value> {
    items
        .into_iter()
        .filter(|item| item.get("state").and_then(Value::as_str) == Some("approved"))
        .collect()
}

struct WorkspaceParts {
    assets: Value,
    candidates: Value,
    branches: Vec<Value>,
    campaign_summary: Vec<Value>,
    campaigns: Vec<Value>,
    can_link_cost: bool,
    cost_sources: Vec<Value>,
    form_readiness: Vec<Value>,
    content_publications: Vec<Value>,
    purchase: Option<MarketingPurchaseEnvelope>,
}

fn assemble_workspace(parts: WorkspaceParts) -> Value {
    let mut data = json!({
        "assets": parts.assets,
        "candidates": parts.candidates,
        "branches": parts.branches,
        "campaignSummary": parts.campaign_summary,
        "campaigns": parts.campaigns,
        "canLinkCost": parts.can_link_cost,
        "costSources": parts.cost_sources,
        "formReadiness": parts.form_readiness,
        "contentPublications": parts.content_publications,
    });
    if let Some(envelope) = parts.purchase {
        let object = data.as_object_mut().expect("workspace object");
        object.insert("purchase".into(), envelope.purchase);
        object.insert("canWrite".into(), json!(envelope.can_write));
        object.insert("costHistory".into(), envelope.cost_history);
    }
    data
}

/// Assemble the workspace on the caller's connection, mirroring
/// `application.marketing.ts` `workspace()` plus the purchase-envelope
/// merge in `adapters/marketing.ts`. Slice boundedness is each
/// port's/read's own SQL duty, as in the retained route.
pub async fn workspace<R: MarketingLeadRepository + ?Sized, P: MarketingWorkspacePorts + ?Sized>(
    actor: &MarketingLeadActor,
    repository: &mut R,
    ports: &P,
    c: &mut PgConnection,
    now: TimestampMillis,
) -> Result<Value, PgTransactionError<BusinessError>> {
    actor.require_read(now)?;
    let profiles = asset_profiles(actor, repository, c, now).await?;
    let assets = serde_json::to_value(&profiles.assets).map_err(|_| source_invalid())?;
    let candidates = lead_candidates(actor, repository, c, now).await?;
    let candidates = serde_json::to_value(&candidates).map_err(|_| source_invalid())?;
    let branches = ports.branches(actor, c).await?;
    let campaign_summary = ports.campaign_summary(actor, c).await?;
    let campaigns = ports.campaigns(actor, c).await?;
    let can_link_cost = can_link_cost(actor);
    let cost_sources = if can_link_cost {
        ports.cost_sources(actor, c).await?
    } else {
        Vec::new()
    };
    let mut form_readiness = Vec::new();
    for asset in &profiles.assets {
        if asset.kind == "form" {
            let readiness = ports
                .form_readiness(actor, c, &asset.configuration_json)
                .await?;
            form_readiness.push(form_readiness_entry(&asset.id, readiness)?);
        }
    }
    let mut content_publications = Vec::new();
    if ports.publications_readable() {
        for asset in &profiles.assets {
            if asset.kind == "content" && asset.status == "active" {
                let items = approved_items(ports.publications(actor, c, &asset.id).await?);
                content_publications.push(json!({"assetId": asset.id, "items": items}));
            }
        }
    }
    let purchase = ports.purchase_envelope(actor, c).await?;
    Ok(assemble_workspace(WorkspaceParts {
        assets,
        candidates,
        branches,
        campaign_summary,
        campaigns,
        can_link_cost,
        cost_sources,
        form_readiness,
        content_publications,
        purchase,
    }))
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(value) => value,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Pool-backed production workspace backend. Composition constructs
/// it with the registered Holding pool, the shared clock, the
/// cross-owner ports and the Account actor resolver, then mounts it
/// as the exact-path GET router's `workspace_backend`.
pub struct PgMarketingWorkspaceBackend {
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    ports: Arc<dyn MarketingWorkspacePorts>,
    resolver: Arc<dyn MarketingWorkspaceActorResolver>,
}

impl PgMarketingWorkspaceBackend {
    pub fn new(
        pool: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        ports: Arc<dyn MarketingWorkspacePorts>,
        resolver: Arc<dyn MarketingWorkspaceActorResolver>,
    ) -> Self {
        Self {
            pool,
            clock,
            ports,
            resolver,
        }
    }

    /// Fail-closed backend: no actor resolver and no workspace ports
    /// are bound, so every read fails before any owner SQL runs.
    pub fn fail_closed(pool: DatabasePool, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self::new(
            pool,
            clock,
            Arc::new(UnboundWorkspacePorts),
            Arc::new(UnboundWorkspaceActorResolver),
        )
    }
}

impl MarketingWorkspaceHttpBackend for PgMarketingWorkspaceBackend {
    fn read<'a>(
        &'a self,
        request: MarketingWorkspaceHttpRequest<'a>,
    ) -> MarketingWorkspaceHttpFuture<'a> {
        Box::pin(async move {
            let now = self.clock.now();
            let actor = self
                .resolver
                .resolve(request.host, request.holding_slug, request.headers, now)
                .await?;
            let company = actor.company_id.clone();
            let pool = self.pool.clone();
            let ports = self.ports.clone();
            let data = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
                    let actor = actor.clone();
                    let ports = ports.clone();
                    Box::pin(async move {
                        let mut repository = PgMarketingLead;
                        workspace(&actor, &mut repository, ports.as_ref(), c, now).await
                    })
                })
                .await
                .map_err(business)?;
            Ok(MarketingWorkspaceHttpResponse {
                data,
                context: json!({"companyId": company}),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };

    fn actor(permissions: &[&str]) -> MarketingLeadActor {
        MarketingLeadActor {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment-1".into(),
            role: None,
            authority_revision: None,
            assignment_version: None,
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            modules: vec!["marketing".into()],
            expires_at: 10_000,
        }
    }

    #[test]
    fn can_link_cost_needs_finance_read_and_records_write() {
        assert!(can_link_cost(&actor(&["records.write", "finance.read"])));
        assert!(!can_link_cost(&actor(&["records.write"])));
        assert!(!can_link_cost(&actor(&["finance.read"])));
        assert!(!can_link_cost(&actor(&[])));
    }

    #[test]
    fn form_entry_merges_id_into_readiness_object() {
        let entry = form_readiness_entry("form-1", json!({"ready": true})).unwrap();
        assert_eq!(entry, json!({"id": "form-1", "ready": true}));
        let error = form_readiness_entry("form-1", json!(["ready"])).unwrap_err();
        assert_eq!(error.code, "MARKETING_SOURCE_INVALID");
    }

    #[test]
    fn approved_items_keeps_only_approved_state() {
        let items = approved_items(vec![
            json!({"id": "a", "state": "approved"}),
            json!({"id": "b", "state": "draft"}),
            json!({"id": "c"}),
        ]);
        assert_eq!(items, vec![json!({"id": "a", "state": "approved"})]);
    }

    #[test]
    fn assemble_matches_ts_workspace_keys_without_envelope() {
        let data = assemble_workspace(WorkspaceParts {
            assets: json!([]),
            candidates: json!([]),
            branches: vec![json!({"id": "branch-1"})],
            campaign_summary: vec![],
            campaigns: vec![],
            can_link_cost: false,
            cost_sources: vec![],
            form_readiness: vec![],
            content_publications: vec![],
            purchase: None,
        });
        assert_eq!(
            data,
            json!({
                "assets": [], "candidates": [],
                "branches": [{"id": "branch-1"}],
                "campaignSummary": [], "campaigns": [],
                "canLinkCost": false, "costSources": [],
                "formReadiness": [], "contentPublications": [],
            })
        );
    }

    #[test]
    fn assemble_merges_purchase_envelope_only_when_present() {
        let data = assemble_workspace(WorkspaceParts {
            assets: json!([]),
            candidates: json!([]),
            branches: vec![],
            campaign_summary: vec![],
            campaigns: vec![],
            can_link_cost: true,
            cost_sources: vec![json!({"id": "journal-1"})],
            form_readiness: vec![],
            content_publications: vec![],
            purchase: Some(MarketingPurchaseEnvelope {
                purchase: json!({"newWork": true, "history": true}),
                can_write: true,
                cost_history: json!(true),
            }),
        });
        assert_eq!(data["purchase"]["newWork"], true);
        assert_eq!(data["canWrite"], true);
        assert_eq!(data["costHistory"], true);
        assert_eq!(data["canLinkCost"], true);
    }

    #[test]
    fn unbound_ports_are_fail_closed_and_unreadable() {
        let ports = UnboundWorkspacePorts;
        assert!(!ports.publications_readable());
        assert_eq!(port_unbound().code, "MARKETING_WORKSPACE_PORT_UNBOUND");
        assert!(matches!(port_unbound().kind, FailureKind::Unavailable));
    }

    struct FixedClock;

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(1_000)
        }
    }

    #[tokio::test]
    async fn fail_closed_backend_rejects_before_any_sql() {
        let config = DatabaseConfig::from_url("postgres://127.0.0.1:1/erpx").unwrap();
        let pool = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
        let backend = PgMarketingWorkspaceBackend::fail_closed(pool, Arc::new(FixedClock));
        let headers = HeaderMap::new();
        let error = backend
            .read(MarketingWorkspaceHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "MARKETING_WORKSPACE_ACTOR_UNBOUND");
        assert!(matches!(error.kind, FailureKind::Unavailable));
    }

    use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};
    use std::sync::Mutex;

    fn identity_facts() -> MarketingActorFacts {
        MarketingActorFacts {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            assignment_id: "assignment-1".into(),
            role: Some("marketer".into()),
            revision: 7,
            assignment_version: 3,
            permissions: vec!["records.read".into(), "records.write".into()],
            modules: vec!["marketing".into()],
            expires_at: 10_000,
            holding_id: "holding-1".into(),
        }
    }

    type SeenIdentity = Option<(bool, Option<(i64, String, i64)>)>;

    struct FakeIdentityPort {
        facts: MarketingActorFacts,
        seen: Mutex<SeenIdentity>,
    }

    impl FakeIdentityPort {
        fn new(facts: MarketingActorFacts) -> Self {
            Self {
                facts,
                seen: Mutex::new(None),
            }
        }
    }

    impl MarketingActorIdentityPort for FakeIdentityPort {
        fn resolve_facts<'a>(
            &'a self,
            request: MarketingActorIdentityRequest<'a>,
        ) -> MarketingActorFactsFuture<'a> {
            Box::pin(async move {
                *self.seen.lock().unwrap() = Some((
                    request.mutation,
                    request.expected.map(|expected| {
                        (
                            expected.revision,
                            expected.assignment_id.as_str().to_owned(),
                            expected.assignment_version,
                        )
                    }),
                ));
                Ok(self.facts.clone())
            })
        }
    }

    fn resolver_headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            HeaderValue::from_str("acme.example.test").unwrap(),
        );
        for (name, value) in pairs {
            headers.insert(
                name.parse::<HeaderName>().unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    fn session_resolver(
        port: Arc<FakeIdentityPort>,
        mutation: bool,
    ) -> SessionMarketingActorResolver<FakeIdentityPort> {
        SessionMarketingActorResolver::new(
            port,
            "acme.example.test",
            "acme",
            "company-1",
            "holding-1",
            mutation,
        )
        .unwrap()
    }

    #[test]
    fn facts_mapping_mirrors_the_composition_actor_builder() {
        let actor = marketing_actor_from_facts(&identity_facts()).unwrap();
        assert_eq!(actor.user_id, "user-1");
        assert_eq!(actor.company_id, "company-1");
        assert_eq!(
            actor.branch_id.as_ref().map(|id| id.as_str()),
            Some("branch-1")
        );
        assert!(actor.department_id.is_none());
        assert_eq!(actor.assignment_id, "assignment-1");
        assert_eq!(actor.role.as_deref(), Some("marketer"));
        assert_eq!(actor.authority_revision, Some(7));
        assert_eq!(actor.assignment_version, Some(3));
        assert_eq!(actor.expires_at, 10_000);
        let mut empty = identity_facts();
        empty.user_id.clear();
        assert_eq!(
            marketing_actor_from_facts(&empty)
                .expect_err("empty user")
                .code,
            "MARKETING_WORKSPACE_ACTOR_UNBOUND"
        );
    }

    #[tokio::test]
    async fn session_resolver_read_mode_resolves_without_an_expected_pin() {
        let mut facts = identity_facts();
        facts.holding_id = "holding-1".into();
        let port = Arc::new(FakeIdentityPort::new(facts));
        let resolver = session_resolver(port.clone(), false);
        let headers = resolver_headers(&[]);
        let actor = resolver
            .resolve(
                "acme.example.test",
                "acme",
                &headers,
                TimestampMillis::new(1_000),
            )
            .await
            .unwrap();
        assert_eq!(actor.company_id, "company-1");
        assert_eq!(*port.seen.lock().unwrap(), Some((false, None)));
    }

    #[tokio::test]
    async fn session_resolver_command_mode_parses_the_expected_selection() {
        let mut facts = identity_facts();
        facts.holding_id = "holding-1".into();
        let port = Arc::new(FakeIdentityPort::new(facts));
        let resolver = session_resolver(port.clone(), true);
        let headers = resolver_headers(&[
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-assignment-version", "3"),
        ]);
        let actor = resolver
            .resolve(
                "acme.example.test",
                "acme",
                &headers,
                TimestampMillis::new(1_000),
            )
            .await
            .unwrap();
        assert_eq!(actor.authority_revision, Some(7));
        assert_eq!(
            *port.seen.lock().unwrap(),
            Some((true, Some((7, "assignment-1".to_owned(), 3))))
        );
    }

    #[tokio::test]
    async fn session_resolver_command_mode_requires_the_context_headers() {
        let mut facts = identity_facts();
        facts.holding_id = "holding-1".into();
        let port = Arc::new(FakeIdentityPort::new(facts));
        let resolver = session_resolver(port, true);
        let headers = resolver_headers(&[]);
        let error = resolver
            .resolve(
                "acme.example.test",
                "acme",
                &headers,
                TimestampMillis::new(1_000),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MARKETING_CONTEXT_REQUIRED");
    }

    #[tokio::test]
    async fn session_resolver_rejects_foreign_scope_and_foreign_facts() {
        let mut facts = identity_facts();
        facts.holding_id = "holding-1".into();
        let port = Arc::new(FakeIdentityPort::new(facts));
        let resolver = session_resolver(port, false);
        let headers = resolver_headers(&[]);
        let foreign_host = resolver
            .resolve(
                "other.example.test",
                "acme",
                &headers,
                TimestampMillis::new(1_000),
            )
            .await
            .unwrap_err();
        assert_eq!(foreign_host.code, "MARKETING_WORKSPACE_ACTOR_UNBOUND");

        let mut foreign_company = identity_facts();
        foreign_company.holding_id = "holding-1".into();
        foreign_company.company_id = "company-2".into();
        let resolver = session_resolver(Arc::new(FakeIdentityPort::new(foreign_company)), false);
        let error = resolver
            .resolve(
                "acme.example.test",
                "acme",
                &headers,
                TimestampMillis::new(1_000),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MARKETING_WORKSPACE_ACTOR_UNBOUND");

        let mut foreign_holding = identity_facts();
        foreign_holding.holding_id = "holding-2".into();
        let resolver = session_resolver(Arc::new(FakeIdentityPort::new(foreign_holding)), false);
        let error = resolver
            .resolve(
                "acme.example.test",
                "acme",
                &headers,
                TimestampMillis::new(1_000),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MARKETING_WORKSPACE_ACTOR_UNBOUND");
    }

    #[test]
    fn session_resolver_constructor_rejects_an_invalid_binding() {
        let port = Arc::new(FakeIdentityPort::new(identity_facts()));
        let error = SessionMarketingActorResolver::new(
            port.clone(),
            "acme.example.test",
            "ACME!",
            "company-1",
            "holding-1",
            false,
        )
        .err()
        .expect("invalid slug");
        assert_eq!(
            error.code,
            "MARKETING_WORKSPACE_ACTOR_CONFIGURATION_INVALID"
        );
        assert!(
            SessionMarketingActorResolver::new(
                port.clone(),
                "acme.example.test",
                "acme",
                "",
                "holding-1",
                false,
            )
            .is_err()
        );
        assert!(
            SessionMarketingActorResolver::new(
                port,
                "acme.example.test",
                "acme",
                "company-1",
                "",
                false,
            )
            .is_err()
        );
    }
}
