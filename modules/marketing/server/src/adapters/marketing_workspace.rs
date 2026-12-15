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
use crate::adapters::lead_candidate::PgMarketingLead;
use crate::adapters::lead_candidate_use_cases::{
    MarketingLeadRepository, asset_profiles, lead_candidates,
};
use crate::adapters::marketing_route_http::{
    MarketingWorkspaceHttpBackend, MarketingWorkspaceHttpFuture, MarketingWorkspaceHttpRequest,
    MarketingWorkspaceHttpResponse,
};
use crate::domain::lead_candidate::{MarketingLeadActor, source_invalid};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, TimestampMillis};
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
}
