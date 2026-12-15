//! Native owner backend and unified exact-path router for
//! `GET|POST /api/v1/holdings/{holdingSlug}/marketing`.
//!
//! The retained TypeScript route (`modules/sales/ui/.../marketing/route.ts`)
//! dispatches one GET query (`id` → candidate detail, absent → workspace)
//! and one POST body (five native attempts, then the campaign link-cost,
//! candidate handoff and remaining create/change fallbacks). The private
//! sub-path routers already own those branches; this module closes the
//! exact path owner-locally:
//!
//! * [`PgNativeR3MarketingBackend`] implements every
//!   [`MarketingLeadCommandHttpBackend`] method the exact POST dispatch
//!   reaches — including `link_campaign_cost` and `handoff_candidate`,
//!   which composition leaves fail-closed today — by running the existing
//!   owner use cases on the Holding pool inside one unit, bracketed by
//!   the same-unit purchase admission port. Session/actor resolution,
//!   purchase inspection, the CRM actor and the statement-commit executor
//!   stay composition duties behind ports; unbound ports fail closed
//!   before any owner SQL, mirroring `marketing_workspace.rs`.
//! * [`native_r3_marketing_http_router`] serves the exact path with the
//!   retained browser envelope (`{data}`, `Cache-Control: private,
//!   no-store`): GET strips the private `{data, context}` transport
//!   reply, POST returns the backend `{data}` reply unchanged.
//!   Destination-link canonicalisation stays the composition wrapper's
//!   duty (work-projection `canonical_envelope`).
use crate::adapters::crm_handoff::handoff_candidate_on_connection;
use crate::adapters::lead_candidate::PgMarketingLead;
use crate::adapters::lead_candidate_command_http::{
    ASSET_BODY_LIMIT, CANDIDATE_BODY_LIMIT, COMMAND_BODY_LIMIT, MarketingAssetReviewHttpRequest,
    MarketingCommandHttpRequest, MarketingLeadCommandHttpBackend, MarketingLeadCommandHttpFuture,
    MarketingLeadCommandHttpRequest, parse_asset_create, parse_asset_review,
    parse_campaign_create, parse_candidate_create, parse_command, parse_engagement,
    parse_handoff, parse_link_cost,
};
use crate::adapters::lead_candidate_http::{
    MarketingLeadHttpBackend, MarketingLeadHttpReadRequest,
};
use crate::adapters::lead_candidate_use_cases::{
    create_asset, create_campaign, create_candidate, record_engagement, review_asset,
};
use crate::adapters::link_cost::{
    CampaignCostLink, MarketingCostLinkCommitPort, MarketingFinanceLinkGuard,
    UnboundMarketingCostLinkCommitPort, UnboundMarketingFinanceLinkGuard,
    link_campaign_cost_on_connection,
};
use crate::adapters::marketing_route_http::{
    MarketingWorkspaceHttpBackend, MarketingWorkspaceHttpRequest, marketing_route_query,
};
use crate::adapters::marketing_workspace::{
    MarketingWorkspaceActorResolver, UnboundWorkspaceActorResolver,
};
use crate::domain::lead_candidate::{
    MarketingAssetCreateInput, MarketingAssetReviewInput, MarketingCampaignCreateInput,
    MarketingLeadActionInput, MarketingLeadActor, MarketingLeadCandidateInput, source_invalid,
};
use crate::domain::marketing_route_command::{MarketingRouteCommand, marketing_route_command};
use crate::domain::native_r3_marketing::{
    NativeR3PurchaseScope, asset_create_scope, asset_review_scope, campaign_create_scope,
    candidate_create_scope, engagement_scope, handoff_scope, link_cost_envelope, link_cost_scope,
    receipt_envelope, strip_transport_context,
};
use erpx_crm_server::public::leads_native::LeadActor;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CommandKey, FailureKind, RecordId, TimestampMillis};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_COMMAND_REQUEST_INVALID",
        "Use one bounded Marketing command.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_ROUTE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn body_too_large() -> BusinessError {
    BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller Marketing command.")
}

fn command_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_COMMAND_UNAVAILABLE",
        "This native Marketing command is unavailable.",
    )
}

fn purchase_unbound() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_PURCHASE_PORT_UNBOUND",
        "The Marketing purchase admission port is not mounted for this workspace.",
    )
}

fn crm_actor_unbound() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_CRM_ACTOR_UNBOUND",
        "The Marketing CRM handoff actor is not mounted for this workspace.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(value) => value,
        PgTransactionError::Persistence(_) => command_unavailable(),
    }
}

/// Same-unit purchase admission for one exact-path command, mirroring
/// the retained `withMarketingPurchasedCommand` /
/// `crmMarketingCandidateTransaction` wrappers and the composition
/// witness flow: `admit` inspects the command receipt prior (replay
/// selects the history purpose), primes the capability boundaries and
/// captures source witnesses; `revalidate` re-checks them after the
/// owner command on the same connection. The returned token is opaque
/// to this crate. Composition binds the commercial purchase reader;
/// the default fails closed before any owner write.
pub trait NativeR3PurchasePort: Send + Sync {
    fn admit<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a MarketingLeadActor,
        scope: &'a NativeR3PurchaseScope,
        key: &'a str,
    ) -> PgWorkFuture<'a, serde_json::Value, BusinessError> {
        let _ = (c, actor, scope, key);
        Box::pin(async { Err(purchase_unbound().into()) })
    }

    #[allow(clippy::too_many_arguments)]
    fn revalidate<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a MarketingLeadActor,
        scope: &'a NativeR3PurchaseScope,
        key: &'a str,
        token: &'a serde_json::Value,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        let _ = (c, actor, scope, key, token);
        Box::pin(async { Err(purchase_unbound().into()) })
    }
}

/// Fail-closed default purchase port.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnboundNativeR3PurchasePort;

impl NativeR3PurchasePort for UnboundNativeR3PurchasePort {}

/// CRM actor for the candidate handoff child lead. Composition builds
/// the CRM `LeadActor` plus selected department from the resolved
/// Marketing actor (the retained route's `crmMarketingCandidateTransaction`
/// authority); the default fails closed so no handoff is attempted
/// without a bound CRM actor.
pub trait NativeR3CrmActorFactory: Send + Sync {
    fn crm_actor(
        &self,
        actor: &MarketingLeadActor,
    ) -> Result<(LeadActor, Option<String>), BusinessError> {
        let _ = actor;
        Err(crm_actor_unbound())
    }
}

/// Fail-closed default CRM actor factory.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnboundNativeR3CrmActorFactory;

impl NativeR3CrmActorFactory for UnboundNativeR3CrmActorFactory {}

/// Pool-backed owner backend for every exact-path POST branch.
/// Composition constructs it with the registered Holding pool, the
/// shared clock, the Account actor resolver, the purchase port, the
/// CRM actor factory, the Finance cost-link guard and the
/// statement-commit port, then mounts it behind
/// [`native_r3_marketing_http_router`] (and may reuse it for the
/// private sub-path routers).
pub struct PgNativeR3MarketingBackend {
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    resolver: Arc<dyn MarketingWorkspaceActorResolver>,
    purchase: Arc<dyn NativeR3PurchasePort>,
    crm_factory: Arc<dyn NativeR3CrmActorFactory>,
    finance_guard: Arc<dyn MarketingFinanceLinkGuard>,
    cost_link_commit: Arc<dyn MarketingCostLinkCommitPort>,
}

impl PgNativeR3MarketingBackend {
    pub fn new(
        pool: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        resolver: Arc<dyn MarketingWorkspaceActorResolver>,
        purchase: Arc<dyn NativeR3PurchasePort>,
        crm_factory: Arc<dyn NativeR3CrmActorFactory>,
        finance_guard: Arc<dyn MarketingFinanceLinkGuard>,
        cost_link_commit: Arc<dyn MarketingCostLinkCommitPort>,
    ) -> Self {
        Self {
            pool,
            clock,
            resolver,
            purchase,
            crm_factory,
            finance_guard,
            cost_link_commit,
        }
    }

    /// Fail-closed backend: no actor resolver or port is bound, so
    /// every command fails before any owner SQL runs.
    pub fn fail_closed(pool: DatabasePool, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self::new(
            pool,
            clock,
            Arc::new(UnboundWorkspaceActorResolver),
            Arc::new(UnboundNativeR3PurchasePort),
            Arc::new(UnboundNativeR3CrmActorFactory),
            Arc::new(UnboundMarketingFinanceLinkGuard),
            Arc::new(UnboundMarketingCostLinkCommitPort),
        )
    }

    async fn resolve(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
        now: TimestampMillis,
    ) -> Result<MarketingLeadActor, BusinessError> {
        self.resolver.resolve(host, holding_slug, headers, now).await
    }

    /// One purchase-bracketed owner unit: admit, run the owner work,
    /// revalidate — all on the caller's serializable connection.
    async fn scoped<T: Send + 'static>(
        &self,
        actor: MarketingLeadActor,
        scope: NativeR3PurchaseScope,
        key: String,
        _now: TimestampMillis,
        work: impl Fn(&mut PgConnection) -> PgWorkFuture<'_, T, BusinessError> + Send + Sync + 'static,
    ) -> Result<T, BusinessError> {
        let purchase = self.purchase.clone();
        let pool = self.pool.clone();
        let work = Arc::new(work);
        PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
                let purchase = purchase.clone();
                let work = work.clone();
                let actor = actor.clone();
                let scope = scope.clone();
                let key = key.clone();
                Box::pin(async move {
                    let token = purchase.admit(c, &actor, &scope, &key).await?;
                    let out = work(c).await?;
                    purchase.revalidate(c, &actor, &scope, &key, &token).await?;
                    Ok(out)
                })
            })
            .await
            .map_err(business)
    }
}

fn command_body<T: serde::de::DeserializeOwned>(body: &serde_json::Value) -> Result<T, BusinessError> {
    serde_json::from_value(body.clone()).map_err(|_| malformed())
}

impl MarketingLeadCommandHttpBackend for PgNativeR3MarketingBackend {
    fn record_engagement<'a>(
        &'a self,
        request: MarketingLeadCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let now = self.clock.now();
            let actor = self
                .resolve(request.host, request.holding_slug, request.headers, now)
                .await?;
            let input: MarketingLeadActionInput = command_body(request.body)?;
            if input.action != "record-engagement" {
                return Err(BusinessError::invalid(
                    "MARKETING_COMMAND_NOT_NATIVE",
                    "Only the native Marketing engagement command is available.",
                ));
            }
            let candidate_id = request.candidate_id.to_owned();
            let key = request.key.as_str().to_owned();
            let scope = engagement_scope(&candidate_id);
            let receipt = self
                .scoped(actor.clone(), scope, key.clone(), now, {
                    let actor = actor.clone();
                    let input = input.clone();
                    let candidate_id = candidate_id.clone();
                    let key = key.clone();
                    move |c: &mut PgConnection| {
                        let actor = actor.clone();
                        let input = input.clone();
                        let candidate_id = candidate_id.clone();
                        let key = key.clone();
                        Box::pin(async move {
                            let mut repository = PgMarketingLead;
                            record_engagement(
                                &actor, &candidate_id, &input, &key, &mut repository, c, now,
                            )
                            .await
                        })
                    }
                })
                .await?;
            receipt_envelope(&receipt)
        })
    }

    fn create_campaign<'a>(
        &'a self,
        request: MarketingCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let now = self.clock.now();
            let actor = self
                .resolve(request.host, request.holding_slug, request.headers, now)
                .await?;
            let input: MarketingCampaignCreateInput = command_body(request.body)?;
            let key = request.key.as_str().to_owned();
            let scope = campaign_create_scope(&key);
            let receipt = self
                .scoped(actor.clone(), scope, key.clone(), now, {
                    let actor = actor.clone();
                    let input = input.clone();
                    let key = key.clone();
                    move |c: &mut PgConnection| {
                        let actor = actor.clone();
                        let input = input.clone();
                        let key = key.clone();
                        Box::pin(async move {
                            let mut repository = PgMarketingLead;
                            create_campaign(&actor, &input, &key, &mut repository, c, now).await
                        })
                    }
                })
                .await?;
            receipt_envelope(&receipt)
        })
    }

    fn create_candidate<'a>(
        &'a self,
        request: MarketingCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let now = self.clock.now();
            let actor = self
                .resolve(request.host, request.holding_slug, request.headers, now)
                .await?;
            let input: MarketingLeadCandidateInput = command_body(request.body)?;
            let key = request.key.as_str().to_owned();
            let scope = candidate_create_scope(&key, &input.form_id);
            let receipt = self
                .scoped(actor.clone(), scope, key.clone(), now, {
                    let actor = actor.clone();
                    let input = input.clone();
                    let key = key.clone();
                    move |c: &mut PgConnection| {
                        let actor = actor.clone();
                        let input = input.clone();
                        let key = key.clone();
                        Box::pin(async move {
                            let mut repository = PgMarketingLead;
                            create_candidate(&actor, &input, &key, &mut repository, c, now).await
                        })
                    }
                })
                .await?;
            receipt_envelope(&receipt)
        })
    }

    fn create_asset<'a>(
        &'a self,
        request: MarketingCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let now = self.clock.now();
            let actor = self
                .resolve(request.host, request.holding_slug, request.headers, now)
                .await?;
            let input: MarketingAssetCreateInput = command_body(request.body)?;
            let key = request.key.as_str().to_owned();
            let scope = asset_create_scope(&key, &input.kind);
            let receipt = self
                .scoped(actor.clone(), scope, key.clone(), now, {
                    let actor = actor.clone();
                    let input = input.clone();
                    let key = key.clone();
                    move |c: &mut PgConnection| {
                        let actor = actor.clone();
                        let input = input.clone();
                        let key = key.clone();
                        Box::pin(async move {
                            let mut repository = PgMarketingLead;
                            create_asset(&actor, &input, &key, &mut repository, c, now).await
                        })
                    }
                })
                .await?;
            receipt_envelope(&receipt)
        })
    }

    fn review_asset<'a>(
        &'a self,
        request: MarketingAssetReviewHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let now = self.clock.now();
            let actor = self
                .resolve(request.host, request.holding_slug, request.headers, now)
                .await?;
            let input: MarketingAssetReviewInput = command_body(request.body)?;
            let asset_id = request.asset_id.to_owned();
            let key = request.key.as_str().to_owned();
            let scope = asset_review_scope(&input.action, &asset_id);
            let receipt = self
                .scoped(actor.clone(), scope, key.clone(), now, {
                    let actor = actor.clone();
                    let input = input.clone();
                    let asset_id = asset_id.clone();
                    let key = key.clone();
                    move |c: &mut PgConnection| {
                        let actor = actor.clone();
                        let input = input.clone();
                        let asset_id = asset_id.clone();
                        let key = key.clone();
                        Box::pin(async move {
                            let mut repository = PgMarketingLead;
                            review_asset(
                                &actor, &asset_id, &input, &key, &mut repository, c, now,
                            )
                            .await
                        })
                    }
                })
                .await?;
            receipt_envelope(&receipt)
        })
    }

    fn link_campaign_cost<'a>(
        &'a self,
        request: MarketingCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            #[derive(serde::Deserialize)]
            #[serde(rename_all = "camelCase", deny_unknown_fields)]
            struct LinkCostBody {
                campaign_id: String,
                journal_line_id: String,
                evidence: String,
            }
            let now = self.clock.now();
            let actor = self
                .resolve(request.host, request.holding_slug, request.headers, now)
                .await?;
            let body: LinkCostBody = command_body(request.body)?;
            let key = request.key.as_str().to_owned();
            let scope = link_cost_scope(&key, &body.campaign_id);
            let guard = self.finance_guard.clone();
            let commit = self.cost_link_commit.clone();
            let result = self
                .scoped(actor.clone(), scope, key.clone(), now, {
                    let actor = actor.clone();
                    let campaign_id = body.campaign_id.clone();
                    let journal_line_id = body.journal_line_id.clone();
                    let evidence = body.evidence.clone();
                    let key = key.clone();
                    let guard = guard.clone();
                    let commit = commit.clone();
                    move |c: &mut PgConnection| {
                        let actor = actor.clone();
                        let campaign_id = campaign_id.clone();
                        let journal_line_id = journal_line_id.clone();
                        let evidence = evidence.clone();
                        let key = key.clone();
                        let guard = guard.clone();
                        let commit = commit.clone();
                        let authority: serde_json::Value =
                            serde_json::from_str(&actor.authority_json())
                                .unwrap_or(serde_json::Value::Object(Default::default()));
                        Box::pin(async move {
                            let link = CampaignCostLink {
                                company_id: &actor.company_id,
                                reviewer_id: &actor.user_id,
                                campaign_id: &campaign_id,
                                journal_line_id: &journal_line_id,
                                evidence: &evidence,
                                command_key: &key,
                            };
                            link_campaign_cost_on_connection(
                                &actor,
                                &link,
                                guard.as_ref(),
                                commit.as_ref(),
                                c,
                                now,
                                authority,
                            )
                            .await
                        })
                    }
                })
                .await?;
            link_cost_envelope(result)
        })
    }

    fn handoff_candidate<'a>(
        &'a self,
        request: MarketingLeadCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let now = self.clock.now();
            let actor = self
                .resolve(request.host, request.holding_slug, request.headers, now)
                .await?;
            let input: MarketingLeadActionInput = command_body(request.body)?;
            if input.action != "handoff" {
                return Err(BusinessError::invalid(
                    "MARKETING_COMMAND_NOT_NATIVE",
                    "Only the native Marketing handoff command is available.",
                ));
            }
            let candidate_id = request.candidate_id.to_owned();
            let key = request.key.as_str().to_owned();
            let scope = handoff_scope(&candidate_id);
            let crm_factory = self.crm_factory.clone();
            let receipt = self
                .scoped(actor.clone(), scope, key.clone(), now, {
                    let actor = actor.clone();
                    let input = input.clone();
                    let candidate_id = candidate_id.clone();
                    let key = key.clone();
                    let crm_factory = crm_factory.clone();
                    move |c: &mut PgConnection| {
                        let actor = actor.clone();
                        let input = input.clone();
                        let candidate_id = candidate_id.clone();
                        let key = key.clone();
                        let crm_factory = crm_factory.clone();
                        Box::pin(async move {
                            let (crm_actor, department_id) = crm_factory.crm_actor(&actor)?;
                            let mut repository = PgMarketingLead;
                            handoff_candidate_on_connection(
                                &actor,
                                &candidate_id,
                                &input,
                                &key,
                                &mut repository,
                                crm_actor,
                                department_id,
                                c,
                                now,
                            )
                            .await
                        })
                    }
                })
                .await?;
            receipt_envelope(&receipt)
        })
    }
}

/// Exact browser-origin target carrying the three existing Marketing
/// backends the retained route dispatches to.
pub struct NativeR3MarketingHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub lead_backend: Arc<dyn MarketingLeadHttpBackend>,
    pub workspace_backend: Arc<dyn MarketingWorkspaceHttpBackend>,
    pub command_backend: Arc<dyn MarketingLeadCommandHttpBackend>,
}

struct NativeR3MarketingHttpState {
    targets: BTreeMap<(String, String), NativeR3MarketingHttpTarget>,
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.len()) && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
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

fn bounded(body: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn target<'a>(
    state: &'a NativeR3MarketingHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a NativeR3MarketingHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn branch_limit(command: &MarketingRouteCommand<'_>) -> usize {
    match command {
        MarketingRouteCommand::CandidateCreate { .. } => CANDIDATE_BODY_LIMIT,
        MarketingRouteCommand::AssetCreate { .. } => ASSET_BODY_LIMIT,
        _ => COMMAND_BODY_LIMIT,
    }
}

/// Register one exact `host` + `holding_slug` target per Holding and
/// serve the retained exact path for both methods.
pub fn native_r3_marketing_http_router(
    targets: Vec<NativeR3MarketingHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/marketing",
            get(read_marketing).post(command_marketing),
        )
        .with_state(Arc::new(NativeR3MarketingHttpState {
            targets: configured,
        })))
}

async fn read_marketing(
    State(state): State<Arc<NativeR3MarketingHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let found = target(&state, request.headers(), &slug)?;
        let query = marketing_route_query(&request)?;
        let host = found.host.clone();
        let holding_slug = found.holding_slug.clone();
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        let reply = match query {
            crate::adapters::marketing_route_http::MarketingRouteQuery::Detail(candidate_id) => {
                found
                    .lead_backend
                    .read(MarketingLeadHttpReadRequest {
                        host: &host,
                        holding_slug: &holding_slug,
                        candidate_id: Some(&candidate_id),
                        headers: &headers,
                    })
                    .await
                    .map(|reply| reply.value())?
            }
            crate::adapters::marketing_route_http::MarketingRouteQuery::Workspace => found
                .workspace_backend
                .read(MarketingWorkspaceHttpRequest {
                    host: &host,
                    holding_slug: &holding_slug,
                    headers: &headers,
                })
                .await
                .map(|reply| reply.value())?,
        };
        strip_transport_context(reply)
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn command_marketing(
    State(state): State<Arc<NativeR3MarketingHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let found = target(&state, request.headers(), &slug)?;
        let parsed = parse_command(request, &found.origin, ASSET_BODY_LIMIT).await?;
        let command = marketing_route_command(&parsed.body)?;
        if parsed.body_len > branch_limit(&command) {
            return Err(body_too_large());
        }
        let host = &found.host;
        let holding_slug = &found.holding_slug;
        let headers = &parsed.headers;
        let key: &CommandKey = &parsed.key;
        let backend = &found.command_backend;
        match command {
            MarketingRouteCommand::RecordEngagement { candidate_id, body } => {
                parse_engagement(&body)?;
                let candidate_id = RecordId::new(candidate_id)?;
                backend
                    .record_engagement(MarketingLeadCommandHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        candidate_id: candidate_id.as_str(),
                        key,
                        body: &body,
                    })
                    .await
            }
            MarketingRouteCommand::CampaignCreate { body } => {
                let input = parse_campaign_create(&body)?;
                let normalized = serde_json::json!({"code": input.code(), "name": input.name()});
                backend
                    .create_campaign(MarketingCommandHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        key,
                        body: &normalized,
                    })
                    .await
            }
            MarketingRouteCommand::CampaignLinkCost { body } => {
                let normalized = parse_link_cost(&body)?;
                backend
                    .link_campaign_cost(MarketingCommandHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        key,
                        body: &normalized,
                    })
                    .await
            }
            MarketingRouteCommand::AssetCreate { body } => {
                let input = parse_asset_create(&body)?;
                let normalized = serde_json::to_value(input).map_err(|_| source_invalid())?;
                backend
                    .create_asset(MarketingCommandHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        key,
                        body: &normalized,
                    })
                    .await
            }
            MarketingRouteCommand::AssetReview { asset_id, body } => {
                let asset_id = RecordId::new(asset_id)?;
                let input = parse_asset_review(&body, asset_id.as_str())?;
                let normalized = serde_json::to_value(input).map_err(|_| source_invalid())?;
                backend
                    .review_asset(MarketingAssetReviewHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        asset_id: asset_id.as_str(),
                        key,
                        body: &normalized,
                    })
                    .await
            }
            MarketingRouteCommand::CandidateCreate { body } => {
                let input = parse_candidate_create(&body)?;
                let normalized = serde_json::to_value(input).map_err(|_| source_invalid())?;
                backend
                    .create_candidate(MarketingCommandHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        key,
                        body: &normalized,
                    })
                    .await
            }
            MarketingRouteCommand::CandidateHandoff { candidate_id, body } => {
                parse_handoff(&body)?;
                let candidate_id = RecordId::new(candidate_id)?;
                backend
                    .handoff_candidate(MarketingLeadCommandHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        candidate_id: candidate_id.as_str(),
                        key,
                        body: &body,
                    })
                    .await
            }
        }
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::lead_candidate_http::{
        MarketingLeadHttpFuture, MarketingLeadHttpResponse,
    };
    use crate::adapters::marketing_route_http::{
        MarketingWorkspaceHttpFuture, MarketingWorkspaceHttpResponse,
    };
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
    }

    fn ok() -> MarketingLeadCommandHttpFuture<'static> {
        Box::pin(async { Ok(json!({"data":{"id":"x-1","version":1}})) })
    }

    impl Probe {
        fn record(&self, label: String) {
            self.seen.lock().unwrap().push(label);
        }
    }

    impl MarketingLeadHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            request: MarketingLeadHttpReadRequest<'a>,
        ) -> MarketingLeadHttpFuture<'a, MarketingLeadHttpResponse> {
            self.record(format!(
                "detail:{}",
                request.candidate_id.unwrap_or_default()
            ));
            Box::pin(async {
                Ok(MarketingLeadHttpResponse {
                    data: json!({"candidate":{"id":"candidate-1"},"history":[]}),
                    context: json!({"companyId":"company-1"}),
                })
            })
        }
    }

    impl MarketingWorkspaceHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            _request: MarketingWorkspaceHttpRequest<'a>,
        ) -> MarketingWorkspaceHttpFuture<'a> {
            self.record("workspace".into());
            Box::pin(async {
                Ok(MarketingWorkspaceHttpResponse {
                    data: json!({"assets":[],"candidates":[]}),
                    context: json!({"companyId":"company-1"}),
                })
            })
        }
    }

    impl MarketingLeadCommandHttpBackend for Probe {
        fn record_engagement<'a>(
            &'a self,
            request: MarketingLeadCommandHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record(format!("engagement:{}", request.candidate_id));
            ok()
        }

        fn create_campaign<'a>(
            &'a self,
            request: MarketingCommandHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record(format!("campaign-create:{}", request.body));
            ok()
        }

        fn create_candidate<'a>(
            &'a self,
            _request: MarketingCommandHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record("candidate-create".into());
            ok()
        }

        fn create_asset<'a>(
            &'a self,
            _request: MarketingCommandHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record("asset-create".into());
            ok()
        }

        fn review_asset<'a>(
            &'a self,
            request: MarketingAssetReviewHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record(format!("asset-review:{}", request.asset_id));
            ok()
        }

        fn link_campaign_cost<'a>(
            &'a self,
            _request: MarketingCommandHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record("link-cost".into());
            Box::pin(async { Ok(json!({"data":{"id":"campaign-cost-k1","version":1}})) })
        }

        fn handoff_candidate<'a>(
            &'a self,
            request: MarketingLeadCommandHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record(format!("handoff:{}", request.candidate_id));
            ok()
        }
    }

    fn target(probe: Arc<Probe>) -> NativeR3MarketingHttpTarget {
        NativeR3MarketingHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            lead_backend: probe.clone(),
            workspace_backend: probe.clone(),
            command_backend: probe,
        }
    }

    #[test]
    fn router_requires_exact_distinct_targets() {
        let probe = Arc::new(Probe::default());
        assert!(native_r3_marketing_http_router(vec![target(probe.clone())]).is_ok());
        assert!(native_r3_marketing_http_router(vec![]).is_err());
        assert!(
            native_r3_marketing_http_router(vec![target(probe.clone()), target(probe)]).is_err()
        );
    }

    async fn roundtrip(addr: std::net::SocketAddr, raw: String) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status line");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body)
    }

    fn post(body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/marketing HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: key-one-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
    }

    #[tokio::test]
    async fn exact_path_dispatches_get_and_post_with_browser_envelope() {
        let probe = Arc::new(Probe::default());
        let router = native_r3_marketing_http_router(vec![target(probe.clone())]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let raw =
            "GET /api/v1/holdings/acme/marketing HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n";
        let (status, body) = roundtrip(addr, raw.to_owned()).await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("\"assets\""), "{body}");
        assert!(!body.contains("context"), "{body}");

        let raw = "GET /api/v1/holdings/acme/marketing?id=candidate-1 HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n";
        let (status, body) = roundtrip(addr, raw.to_owned()).await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("candidate-1"), "{body}");
        assert!(!body.contains("context"), "{body}");

        for body in [
            r#"{"entity":"candidate","id":"candidate-1","action":"record-engagement","expectedVersion":2,"eventType":"email-open","channel":"email","reason":"Opened the follow-up"}"#,
            r#"{"entity":"campaign","action":"create","code":"SPRING26","name":"Spring campaign"}"#,
            r#"{"entity":"campaign","action":"link-cost","campaignId":"campaign-1","journalLineId":"journal-1","evidence":"Spring spend"}"#,
            r#"{"entity":"asset","kind":"form","name":"Spring form","configuration":{"consentRequired":true},"preview":{}}"#,
            r#"{"entity":"asset","id":"asset-1","action":"activate","expectedVersion":1,"reason":"Approved profile"}"#,
            r#"{"entity":"candidate","formId":"form-1","formVersion":1,"branchId":"branch-1","contactName":"Ada","contactDetail":"ada@example.com","consentEvidence":"Signed consent","attribution":{"source":"spring"},"brief":"Needs follow-up"}"#,
            r#"{"entity":"candidate","id":"candidate-1","action":"handoff","expectedVersion":1,"reason":"Consent reviewed","dueDate":"2026-03-08"}"#,
        ] {
            let (status, text) = roundtrip(addr, post(body)).await;
            assert_eq!(status, 200, "{body} -> {text}");
        }

        let no_key = "POST /api/v1/holdings/acme/marketing HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, text) = roundtrip(addr, no_key.to_owned()).await;
        assert_eq!(status, 422, "{text}");
        assert!(text.contains("COMMAND_KEY_REQUIRED"), "{text}");

        let bad_origin = "POST /api/v1/holdings/acme/marketing HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nIdempotency-Key: key-one-1\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, text) = roundtrip(addr, bad_origin.to_owned()).await;
        assert_eq!(status, 403, "{text}");
        assert!(text.contains("ORIGIN_FORBIDDEN"), "{text}");

        let (status, text) = roundtrip(
            addr,
            post(r#"{"entity":"asset","kind":"form","name":"Spring form","configuration":{}}"#),
        )
        .await;
        assert_eq!(status, 422, "{text}");
        assert!(text.contains("MARKETING_ASSET_INPUT_INVALID"), "{text}");

        let (status, text) = roundtrip(
            addr,
            post(r#"{"entity":"campaign","action":"archive","campaignId":"campaign-1"}"#),
        )
        .await;
        assert_eq!(status, 422, "{text}");
        assert!(text.contains("MARKETING_COMMAND_REQUEST_INVALID"), "{text}");

        server.abort();
        let seen = probe.seen.lock().unwrap().clone();
        assert_eq!(
            seen,
            vec![
                "workspace".to_owned(),
                "detail:candidate-1".to_owned(),
                "engagement:candidate-1".to_owned(),
                "campaign-create:{\"code\":\"SPRING26\",\"name\":\"Spring campaign\"}".to_owned(),
                "link-cost".to_owned(),
                "asset-create".to_owned(),
                "asset-review:asset-1".to_owned(),
                "candidate-create".to_owned(),
                "handoff:candidate-1".to_owned(),
            ]
        );
    }
}
