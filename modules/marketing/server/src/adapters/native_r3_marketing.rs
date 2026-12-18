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
    MarketingLeadCommandHttpRequest, parse_asset_create, parse_asset_review, parse_campaign_create,
    parse_candidate_create, parse_command, parse_engagement, parse_handoff, parse_link_cost,
};
use crate::adapters::lead_candidate_http::{
    MarketingLeadHttpBackend, MarketingLeadHttpReadRequest,
};
use crate::adapters::lead_candidate_use_cases::{
    create_asset, create_campaign, create_candidate, record_engagement, review_asset,
};
use crate::adapters::link_cost::{
    CampaignCostLink, MarketingCostLinkCommitPort, MarketingFinanceLinkGuard,
    PgMarketingFinanceLinkGuard, UnboundMarketingCostLinkCommitPort,
    UnboundMarketingFinanceLinkGuard, link_campaign_cost_on_connection,
};
use crate::adapters::native_commit_postgres::PgMarketingCostLinkCommitPort;
use crate::adapters::marketing_route_http::{
    MarketingWorkspaceHttpBackend, MarketingWorkspaceHttpRequest, marketing_route_query,
};
use crate::adapters::marketing_workspace::{
    MarketingPurchaseEnvelope, MarketingWorkspaceActorResolver, MarketingWorkspacePorts,
    UnboundWorkspaceActorResolver,
};
use crate::adapters::native_command_sql::statement;
use crate::adapters::native_lane_40::postgres::campaign_summary_sql;
use crate::adapters::native_public_presentation::{
    ContentRow, MediaRow, PgUnit, Unit as PresentationUnit, presentation_value,
};
use crate::adapters::native_public_submission::domain::refs;
use crate::adapters::native_read::{ReadScope, bind as bind_read_plan};
use crate::domain::lead_candidate::{
    MarketingAssetCreateInput, MarketingAssetReviewInput, MarketingCampaignCreateInput,
    MarketingLeadActionInput, MarketingLeadActor, MarketingLeadCandidateInput, source_invalid,
};
use crate::domain::marketing_route_command::{MarketingRouteCommand, marketing_route_command};
use crate::domain::native_r3_marketing::{
    NativeR3PurchaseAdmission, NativeR3PurchasePurpose, NativeR3PurchaseScope, asset_create_scope,
    asset_review_scope, campaign_create_scope, candidate_create_scope, engagement_scope,
    handoff_scope, link_cost_envelope, link_cost_scope, purchase_admission, receipt_envelope,
    strip_transport_context,
};
use crate::public::native_read::{
    RD_BRANCHES, RD_COMMAND_RECEIPT_PRIOR, RD_PURCHASE_SOURCE_ASSET, RD_PURCHASE_SOURCE_CAMPAIGN,
    RD_PURCHASE_SOURCE_CAMPAIGN_COST, RD_PURCHASE_SOURCE_CANDIDATE,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, PurchaseWitness,
};
use erpx_crm_server::public::leads_native::LeadActor;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, RecordId, TimestampMillis,
};
use sqlx::{PgConnection, Row};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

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

fn workspace_port_unbound() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_WORKSPACE_PORT_UNBOUND",
        "A required Marketing workspace source is not mounted for this workspace.",
    )
}

fn workspace_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_WORKSPACE_UNAVAILABLE",
        "The Marketing workspace is unavailable.",
    )
}

/// Renumber a registered plan's `?` placeholders to positional `$n`
/// binds for sqlx. The registered branches and receipt-prior plans
/// contain no literal `?`; the bind-count guard rejects any plan whose
/// placeholder count drifts from its bound values.
fn renumber_placeholders(sql: &str, bind_count: usize) -> Result<String, BusinessError> {
    let mut out = String::with_capacity(sql.len() + bind_count * 2);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    if index != bind_count {
        return Err(workspace_unavailable());
    }
    Ok(out)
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
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, serde_json::Value, BusinessError> {
        let _ = (c, actor, scope, key, now);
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
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        let _ = (c, actor, scope, key, token, now);
        Box::pin(async { Err(purchase_unbound().into()) })
    }
}

/// Fail-closed default purchase port.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnboundNativeR3PurchasePort;

impl NativeR3PurchasePort for UnboundNativeR3PurchasePort {}

/// Prior-receipt verdict for one command, on the registered
/// `command-receipt-prior` plan (key/operation/target/actor/company):
/// the retained wrapper's replay check that selects `History`.
async fn command_replayed(
    c: &mut PgConnection,
    actor: &MarketingLeadActor,
    scope: &NativeR3PurchaseScope,
    key: &str,
) -> Result<bool, BusinessError> {
    let read_scope = ReadScope {
        command_id: Some(key),
        operation: Some(scope.operation),
        record_id: Some(&scope.target_id),
        actor_id: Some(&actor.user_id),
        company_id: Some(&actor.company_id),
        ..ReadScope::default()
    };
    let plan = bind_read_plan(RD_COMMAND_RECEIPT_PRIOR, &read_scope)?;
    let sql = renumber_placeholders(plan.sql, plan.binds.len())?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in &plan.binds {
        query = query.bind(bind.as_deref());
    }
    let prior = query
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| command_unavailable())?;
    match prior {
        Some(row) => row
            .try_get::<i32, _>(0)
            .map(|_| true)
            .map_err(|_| command_unavailable()),
        None => Ok(false),
    }
}

/// Composition purchase inspection over resolved admission facts:
/// capability inspection (`inspect`) and the same-unit revalidation
/// (`revalidate`), mirroring `PgCompanyPurchaseReader`
/// witness/revalidate. The returned token is opaque here;
/// [`ScopedPurchasePort`] wraps it with the admission and the captured
/// source-row witnesses so revalidation replays the exact facts
/// admitted. Defaults fail closed.
pub trait NativeR3PurchaseInspector: Send + Sync {
    fn inspect<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a MarketingLeadActor,
        admission: &'a NativeR3PurchaseAdmission,
        key: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, serde_json::Value, BusinessError> {
        let _ = (c, actor, admission, key, now);
        Box::pin(async { Err(purchase_unbound().into()) })
    }

    #[allow(clippy::too_many_arguments)]
    fn revalidate<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a MarketingLeadActor,
        admission: &'a NativeR3PurchaseAdmission,
        key: &'a str,
        token: &'a serde_json::Value,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        let _ = (c, actor, admission, key, token, now);
        Box::pin(async { Err(purchase_unbound().into()) })
    }
}

/// Fail-closed default purchase inspector.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnboundNativeR3PurchaseInspector;

impl NativeR3PurchaseInspector for UnboundNativeR3PurchaseInspector {}

fn capability_purpose(purpose: NativeR3PurchasePurpose) -> CapabilityPurpose {
    match purpose {
        NativeR3PurchasePurpose::NewWork => CapabilityPurpose::NewWork,
        NativeR3PurchasePurpose::SettleExisting => CapabilityPurpose::SettleExisting,
        NativeR3PurchasePurpose::History => CapabilityPurpose::History,
    }
}

fn purchase_request(
    admission: &NativeR3PurchaseAdmission,
    mode: PackageEnforcementMode,
) -> PurchaseRequest {
    PurchaseRequest {
        capabilities: admission.capabilities.clone(),
        purpose: capability_purpose(admission.purpose),
        mode,
    }
}

/// The link-cost wrapper's second scope (`purchases.ts:50`): the
/// `finance.accounting` history check, always `History` purpose.
fn finance_history_request(mode: PackageEnforcementMode) -> PurchaseRequest {
    PurchaseRequest {
        capabilities: vec!["finance.accounting".to_owned()],
        purpose: CapabilityPurpose::History,
        mode,
    }
}

/// Commercial witnesses retained between `inspect` and its matching
/// `revalidate`: `PurchaseWitness` has no public constructor, so the
/// inspector (not the opaque JSON token) carries the struct.
struct RetainedPurchaseWitnesses {
    primary: PurchaseWitness,
    finance_history: Option<PurchaseWitness>,
}

/// Owner-local [`NativeR3PurchaseInspector`] over
/// `PgCompanyPurchaseReader`: one instance per Holding (composition
/// supplies the `HoldingId`, the current `CommercialCatalogue` and the
/// resolved `PackageEnforcementMode`), shared as `Arc` across that
/// Holding's commands. `inspect` runs the admitted capabilities (plus
/// the `finance.accounting` history scope when `finance_history`),
/// requires them allowed under `mode`, retains the returned witness
/// keyed by its transaction-bound token string, and returns that
/// string as the token; `revalidate` removes the retained entry and
/// revalidates it on the caller's connection. A token this instance
/// never issued (or already consumed) fails closed as an invalid
/// Marketing source. Entries are removed on `revalidate`; a unit that
/// fails between inspect and revalidate leaves its entry behind,
/// bounded by the failed units.
pub struct PgNativeR3PurchaseInspector {
    holding_id: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
    mode: PackageEnforcementMode,
    witnesses: Mutex<HashMap<String, RetainedPurchaseWitnesses>>,
}

impl PgNativeR3PurchaseInspector {
    pub fn new(
        holding_id: HoldingId,
        catalogue: Arc<CommercialCatalogue>,
        mode: PackageEnforcementMode,
    ) -> Self {
        Self {
            holding_id,
            catalogue,
            mode,
            witnesses: Mutex::new(HashMap::new()),
        }
    }

    fn retain(
        &self,
        token: String,
        retained: RetainedPurchaseWitnesses,
    ) -> Result<(), BusinessError> {
        let mut witnesses = self.witnesses.lock().map_err(|_| source_invalid())?;
        witnesses.insert(token, retained);
        Ok(())
    }

    fn take(&self, token: &str) -> Result<RetainedPurchaseWitnesses, BusinessError> {
        let mut witnesses = self.witnesses.lock().map_err(|_| source_invalid())?;
        witnesses.remove(token).ok_or_else(source_invalid)
    }
}

impl NativeR3PurchaseInspector for PgNativeR3PurchaseInspector {
    fn inspect<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a MarketingLeadActor,
        admission: &'a NativeR3PurchaseAdmission,
        _key: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, serde_json::Value, BusinessError> {
        Box::pin(async move {
            let company_id = CompanyId::new(actor.company_id.clone())?;
            let mut reader = PgCompanyPurchaseReader::new(
                self.holding_id.clone(),
                company_id,
                c,
                self.catalogue.as_ref(),
            );
            let inspection = reader
                .inspect(&purchase_request(admission, self.mode), now)
                .await?;
            let primary = inspection.require_allowed()?.clone();
            let finance_history = match admission.finance_history {
                true => {
                    let inspection = reader
                        .inspect(&finance_history_request(self.mode), now)
                        .await?;
                    Some(inspection.require_allowed()?.clone())
                }
                false => None,
            };
            let token = primary.as_str().to_owned();
            self.retain(
                token.clone(),
                RetainedPurchaseWitnesses {
                    primary,
                    finance_history,
                },
            )?;
            Ok(serde_json::json!(token))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn revalidate<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a MarketingLeadActor,
        _admission: &'a NativeR3PurchaseAdmission,
        _key: &'a str,
        token: &'a serde_json::Value,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let token = token.as_str().ok_or_else(source_invalid)?;
            let retained = self.take(token)?;
            let company_id = CompanyId::new(actor.company_id.clone())?;
            let mut reader = PgCompanyPurchaseReader::new(
                self.holding_id.clone(),
                company_id,
                c,
                self.catalogue.as_ref(),
            );
            let current = reader.revalidate(&retained.primary, now).await?;
            current.require_allowed()?;
            if let Some(finance_history) = &retained.finance_history {
                let current = reader.revalidate(finance_history, now).await?;
                current.require_allowed()?;
            }
            Ok(())
        })
    }
}

/// Owner-local [`NativeR3PurchasePort`] over a composition
/// [`NativeR3PurchaseInspector`]: resolves the prior-receipt replay
/// verdict on the caller's connection, maps the branch scope through
/// [`purchase_admission`], delegates inspection/revalidation, and
/// brackets the owner command with the retained source-row witnesses
/// (`withMarketingPurchasedCommand`): `admit` captures the existing
/// target witness (existing-source commands, and replayed commands)
/// and every extra source witness before inspection; `revalidate`
/// rereads the target and each source and fails with
/// `MARKETING_SOURCE_CHANGED` on any drift before the inspector
/// revalidates. The admit token wraps `{admission, token, existing,
/// sources}` so revalidation cannot drift when the owner command
/// writes its receipt inside the same unit. Composition binds the
/// commercial reader plus any receipt-ledger lock its policy requires
/// (cf. workflow `asset_purchase_receipt`).
pub struct ScopedPurchasePort<I: NativeR3PurchaseInspector> {
    inspector: I,
}

impl<I: NativeR3PurchaseInspector> ScopedPurchasePort<I> {
    pub fn new(inspector: I) -> Self {
        Self { inspector }
    }

    pub fn inspector(&self) -> &I {
        &self.inspector
    }
}

impl ScopedPurchasePort<UnboundNativeR3PurchaseInspector> {
    /// Fail-closed scoped port: every admission fails before inspection.
    pub fn fail_closed() -> Self {
        Self::new(UnboundNativeR3PurchaseInspector)
    }
}

fn source_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MARKETING_SOURCE_NOT_FOUND",
        "The original Marketing source is unavailable in this workspace.",
    )
}

fn source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MARKETING_SOURCE_CHANGED",
        "The original Marketing source changed before commit.",
    )
}

fn source_changed_captured() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MARKETING_SOURCE_CHANGED",
        "The captured Marketing source changed before commit.",
    )
}

fn purchase_source_kind(target_kind: &str) -> Result<&'static str, BusinessError> {
    match target_kind {
        "asset" => Ok(RD_PURCHASE_SOURCE_ASSET),
        "candidate" => Ok(RD_PURCHASE_SOURCE_CANDIDATE),
        "campaign" => Ok(RD_PURCHASE_SOURCE_CAMPAIGN),
        "campaign-cost" => Ok(RD_PURCHASE_SOURCE_CAMPAIGN_COST),
        _ => Err(source_invalid()),
    }
}

/// One purchase-source witness on the caller's connection, on the
/// registered `marketing-purchase-source-*` plan (record/company/
/// branch/department binds) exactly as the retained wrapper's
/// `source()` reads it. An absent source is the retained 404.
async fn purchase_source_witness(
    c: &mut PgConnection,
    actor: &MarketingLeadActor,
    target_kind: &str,
    target_id: &str,
) -> Result<String, BusinessError> {
    let read_scope = ReadScope {
        record_id: Some(target_id),
        company_id: Some(&actor.company_id),
        branch_id: actor.branch_id.as_ref().map(|id| id.as_str()),
        department_id: actor.department_id.as_ref().map(|id| id.as_str()),
        ..ReadScope::default()
    };
    let plan = bind_read_plan(purchase_source_kind(target_kind)?, &read_scope)?;
    let sql = renumber_placeholders(plan.sql, plan.binds.len())?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in &plan.binds {
        query = query.bind(bind.as_deref());
    }
    let row = query
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| command_unavailable())?;
    match row {
        Some(row) => row
            .try_get::<String, _>("witness")
            .map_err(|_| command_unavailable()),
        None => Err(source_not_found()),
    }
}

/// Source-row witnesses captured at admit: the existing-target witness
/// when the scope carries one (or the command replays) and one witness
/// per extra source, mirroring the retained `before`/`sources` reads.
#[derive(Clone, Debug)]
struct CapturedSources {
    existing: Option<String>,
    items: Vec<(&'static str, String, String)>,
}

async fn capture_sources(
    c: &mut PgConnection,
    actor: &MarketingLeadActor,
    admission: &NativeR3PurchaseAdmission,
    replayed: bool,
) -> Result<CapturedSources, BusinessError> {
    let existing = if admission.existing_witness || replayed {
        Some(purchase_source_witness(c, actor, admission.target_kind, &admission.target_id).await?)
    } else {
        None
    };
    let mut items = Vec::with_capacity(admission.sources.len());
    for (kind, id) in &admission.sources {
        let witness = purchase_source_witness(c, actor, kind, id).await?;
        items.push((*kind, id.clone(), witness));
    }
    Ok(CapturedSources { existing, items })
}

fn require_existing_unchanged(captured: Option<&str>, after: &str) -> Result<(), BusinessError> {
    match captured {
        Some(witness) if witness != after => Err(source_changed()),
        _ => Ok(()),
    }
}

fn require_source_unchanged(captured: &str, after: &str) -> Result<(), BusinessError> {
    if captured != after {
        return Err(source_changed_captured());
    }
    Ok(())
}

fn admission_token(
    admission: &NativeR3PurchaseAdmission,
    token: serde_json::Value,
    captured: &CapturedSources,
) -> Result<serde_json::Value, BusinessError> {
    Ok(serde_json::json!({
        "admission": serde_json::to_value(admission).map_err(|_| source_invalid())?,
        "token": token,
        "existing": captured.existing,
        "sources": captured
            .items
            .iter()
            .map(|(kind, id, witness)| serde_json::json!([kind, id, witness]))
            .collect::<Vec<_>>(),
    }))
}

fn split_admission_token(
    token: &serde_json::Value,
) -> Result<
    (
        NativeR3PurchaseAdmission,
        serde_json::Value,
        CapturedSources,
    ),
    BusinessError,
> {
    // Manual parse: admission carries `&'static str` facts, so it has no
    // general `Deserialize`; the closed operation/kind sets below are
    // exactly the values `purchase_admission` can emit.
    let raw = token.get("admission").ok_or_else(source_invalid)?;
    let text = |field: &str| {
        raw.get(field)
            .and_then(serde_json::Value::as_str)
            .ok_or_else(source_invalid)
    };
    let operation = match text("operation")? {
        "marketing.campaign.create" => "marketing.campaign.create",
        "marketing.campaign.link-cost" => "marketing.campaign.link-cost",
        "marketing.candidate.create" => "marketing.candidate.create",
        "marketing.asset.create" => "marketing.asset.create",
        "marketing.asset.activate" => "marketing.asset.activate",
        "marketing.asset.reject" => "marketing.asset.reject",
        "marketing.asset.retire" => "marketing.asset.retire",
        "marketing.candidate.engagement" => "marketing.candidate.engagement",
        "marketing.candidate.handoff" => "marketing.candidate.handoff",
        _ => return Err(source_invalid()),
    };
    let target_kind = match text("target_kind")? {
        "campaign" => "campaign",
        "campaign-cost" => "campaign-cost",
        "candidate" => "candidate",
        "asset" => "asset",
        _ => return Err(source_invalid()),
    };
    let purpose = match text("purpose")? {
        "NewWork" => NativeR3PurchasePurpose::NewWork,
        "SettleExisting" => NativeR3PurchasePurpose::SettleExisting,
        "History" => NativeR3PurchasePurpose::History,
        _ => return Err(source_invalid()),
    };
    let strings = |field: &str| -> Result<Vec<String>, BusinessError> {
        raw.get(field)
            .and_then(serde_json::Value::as_array)
            .ok_or_else(source_invalid)?
            .iter()
            .map(|value| value.as_str().map(str::to_owned).ok_or_else(source_invalid))
            .collect()
    };
    let sources = raw
        .get("sources")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(source_invalid)?
        .iter()
        .map(|pair| {
            let pair = pair.as_array().ok_or_else(source_invalid)?;
            if pair.len() != 2 {
                return Err(source_invalid());
            }
            let kind = match pair[0].as_str() {
                Some("campaign") => "campaign",
                Some("asset") => "asset",
                _ => return Err(source_invalid()),
            };
            let id = pair[1].as_str().ok_or_else(source_invalid)?.to_owned();
            Ok((kind, id))
        })
        .collect::<Result<Vec<_>, BusinessError>>()?;
    let flag = |field: &str| {
        raw.get(field)
            .and_then(serde_json::Value::as_bool)
            .ok_or_else(source_invalid)
    };
    let admission = NativeR3PurchaseAdmission {
        operation,
        target_kind,
        target_id: text("target_id")?.to_owned(),
        capabilities: strings("capabilities")?,
        purpose,
        finance_history: flag("finance_history")?,
        existing_witness: flag("existing_witness")?,
        sources,
    };
    let existing = match token.get("existing") {
        Some(serde_json::Value::Null) => None,
        Some(value) => Some(value.as_str().ok_or_else(source_invalid)?.to_owned()),
        None => return Err(source_invalid()),
    };
    let items = token
        .get("sources")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(source_invalid)?
        .iter()
        .map(|triple| {
            let triple = triple.as_array().ok_or_else(source_invalid)?;
            if triple.len() != 3 {
                return Err(source_invalid());
            }
            let kind = match triple[0].as_str() {
                Some("campaign") => "campaign",
                Some("asset") => "asset",
                _ => return Err(source_invalid()),
            };
            let id = triple[1].as_str().ok_or_else(source_invalid)?.to_owned();
            let witness = triple[2].as_str().ok_or_else(source_invalid)?.to_owned();
            Ok((kind, id, witness))
        })
        .collect::<Result<Vec<_>, BusinessError>>()?;
    if items.len() != admission.sources.len()
        || items.iter().zip(&admission.sources).any(
            |((kind, id, _), (expected_kind, expected_id))| {
                *kind != *expected_kind || id != expected_id
            },
        )
    {
        return Err(source_invalid());
    }
    let inner = token.get("token").cloned().ok_or_else(source_invalid)?;
    Ok((admission, inner, CapturedSources { existing, items }))
}

impl<I: NativeR3PurchaseInspector> NativeR3PurchasePort for ScopedPurchasePort<I> {
    fn admit<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a MarketingLeadActor,
        scope: &'a NativeR3PurchaseScope,
        key: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, serde_json::Value, BusinessError> {
        Box::pin(async move {
            let replayed = command_replayed(c, actor, scope, key)
                .await
                .map_err(PgTransactionError::Business)?;
            let admission = purchase_admission(scope, replayed);
            let captured = capture_sources(c, actor, &admission, replayed)
                .await
                .map_err(PgTransactionError::Business)?;
            let token = self
                .inspector
                .inspect(c, actor, &admission, key, now)
                .await?;
            admission_token(&admission, token, &captured).map_err(PgTransactionError::Business)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn revalidate<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a MarketingLeadActor,
        scope: &'a NativeR3PurchaseScope,
        key: &'a str,
        token: &'a serde_json::Value,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let (admission, inner, captured) =
                split_admission_token(token).map_err(PgTransactionError::Business)?;
            if admission.operation != scope.operation || admission.target_id != scope.target_id {
                return Err(PgTransactionError::Business(source_invalid()));
            }
            let after =
                purchase_source_witness(c, actor, admission.target_kind, &admission.target_id)
                    .await
                    .map_err(PgTransactionError::Business)?;
            require_existing_unchanged(captured.existing.as_deref(), &after)
                .map_err(PgTransactionError::Business)?;
            for (kind, id, witness) in &captured.items {
                let current = purchase_source_witness(c, actor, kind, id)
                    .await
                    .map_err(PgTransactionError::Business)?;
                require_source_unchanged(witness, &current)
                    .map_err(PgTransactionError::Business)?;
            }
            self.inspector
                .revalidate(c, actor, &admission, key, &inner, now)
                .await
        })
    }
}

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

/// Pure CRM actor mapping, mirroring composition `crm.rs::actor_for`:
/// the same user/company, CRM capability flags from the resolved
/// Marketing permissions, empty person-link set, and the selected
/// department as the handoff department. Composition may wrap this
/// factory to enrich `same_person_ids`; the mapping itself needs no
/// session or SQL.
pub fn crm_actor_from_marketing_actor(actor: &MarketingLeadActor) -> (LeadActor, Option<String>) {
    let has = |permission: &str| actor.permissions.iter().any(|value| value == permission);
    (
        LeadActor {
            user_id: actor.user_id.clone(),
            company_id: actor.company_id.clone(),
            can_read: has("commerce.read"),
            can_sales: has("commerce.sales"),
            can_manage: has("commerce.approve"),
            can_pms: has("pms.read"),
            can_support: has("support.read"),
            same_person_ids: Vec::new(),
        },
        actor
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
    )
}

/// CRM actor factory binding the pure [`crm_actor_from_marketing_actor`]
/// mapping; composition mounts it directly or wraps it to enrich the
/// person-link set.
#[derive(Clone, Copy, Debug, Default)]
pub struct DirectNativeR3CrmActorFactory;

impl NativeR3CrmActorFactory for DirectNativeR3CrmActorFactory {
    fn crm_actor(
        &self,
        actor: &MarketingLeadActor,
    ) -> Result<(LeadActor, Option<String>), BusinessError> {
        Ok(crm_actor_from_marketing_actor(actor))
    }
}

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

    pub fn with_owner_ports(
        pool: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        resolver: Arc<dyn MarketingWorkspaceActorResolver>,
        holding_id: HoldingId,
        catalogue: Arc<CommercialCatalogue>,
        mode: PackageEnforcementMode,
    ) -> Self {
        Self::new(
            pool,
            clock,
            resolver,
            Arc::new(ScopedPurchasePort::new(PgNativeR3PurchaseInspector::new(
                holding_id,
                catalogue,
                mode,
            ))),
            Arc::new(DirectNativeR3CrmActorFactory),
            Arc::new(PgMarketingFinanceLinkGuard),
            Arc::new(PgMarketingCostLinkCommitPort::new()),
        )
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
        self.resolver
            .resolve(host, holding_slug, headers, now)
            .await
    }

    /// One purchase-bracketed owner unit: admit, run the owner work,
    /// revalidate — all on the caller's serializable connection.
    async fn scoped<T: Send + 'static>(
        &self,
        actor: MarketingLeadActor,
        scope: NativeR3PurchaseScope,
        key: String,
        now: TimestampMillis,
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
                    let token = purchase.admit(c, &actor, &scope, &key, now).await?;
                    let out = work(c).await?;
                    purchase
                        .revalidate(c, &actor, &scope, &key, &token, now)
                        .await?;
                    Ok(out)
                })
            })
            .await
            .map_err(business)
    }
}

/// Workspace branches on the caller's connection, on the registered
/// `marketing-branches` plan (company + nullable branch scope):
/// `{id, name}` rows exactly as the retained workspace returns them.
async fn branch_rows(
    actor: &MarketingLeadActor,
    c: &mut PgConnection,
) -> Result<Vec<serde_json::Value>, BusinessError> {
    let read_scope = ReadScope {
        company_id: Some(&actor.company_id),
        branch_id: actor.branch_id.as_ref().map(|id| id.as_str()),
        ..ReadScope::default()
    };
    let plan = bind_read_plan(RD_BRANCHES, &read_scope)?;
    let sql = renumber_placeholders(plan.sql, plan.binds.len())?;
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in &plan.binds {
        query = query.bind(bind.as_deref());
    }
    let rows = query
        .fetch_all(&mut *c)
        .await
        .map_err(|_| workspace_unavailable())?;
    rows.into_iter()
        .map(|row| {
            Ok(serde_json::json!({
                "id": row.try_get::<String, _>("id").map_err(|_| workspace_unavailable())?,
                "name": row.try_get::<String, _>("name").map_err(|_| workspace_unavailable())?,
            }))
        })
        .collect()
}

/// Workspace campaign summary on the caller's connection, mirroring
/// the lane-40 reader's `fetch_summary` shaping over
/// [`campaign_summary_sql`] (company/branch/department binds).
async fn campaign_summary_rows(
    actor: &MarketingLeadActor,
    enforced: bool,
    c: &mut PgConnection,
) -> Result<Vec<serde_json::Value>, BusinessError> {
    let sql = campaign_summary_sql(enforced);
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_ref().map(|id| id.as_str()))
        .bind(actor.department_id.as_ref().map(|id| id.as_str()))
        .fetch_all(&mut *c)
        .await
        .map_err(|_| workspace_unavailable())?;
    rows.into_iter()
        .map(|row| {
            Ok(serde_json::json!({
                "company_id": row.try_get::<String, _>("company_id").map_err(|_| workspace_unavailable())?,
                "campaign": row.try_get::<String, _>("campaign").map_err(|_| workspace_unavailable())?,
                "source": row.try_get::<String, _>("source").map_err(|_| workspace_unavailable())?,
                "captured": row.try_get::<i64, _>("captured").map_err(|_| workspace_unavailable())?,
                "pending": row.try_get::<i64, _>("pending").map_err(|_| workspace_unavailable())?,
                "handed_off": row.try_get::<i64, _>("handed_off").map_err(|_| workspace_unavailable())?,
                "rejected": row.try_get::<i64, _>("rejected").map_err(|_| workspace_unavailable())?,
            }))
        })
        .collect()
}

/// Workspace campaign ledger on the caller's connection, on the owner
/// `marketing_campaigns_read` statement (company bind, code order):
/// `{id, code, name, version}` rows.
async fn campaign_rows(
    actor: &MarketingLeadActor,
    c: &mut PgConnection,
) -> Result<Vec<serde_json::Value>, BusinessError> {
    let read = statement("marketing_campaigns_read").ok_or_else(workspace_unavailable)?;
    let rows = sqlx::query(read.sql)
        .bind(&actor.company_id)
        .fetch_all(&mut *c)
        .await
        .map_err(|_| workspace_unavailable())?;
    rows.into_iter()
        .map(|row| {
            Ok(serde_json::json!({
                "id": row.try_get::<String, _>("id").map_err(|_| workspace_unavailable())?,
                "code": row.try_get::<String, _>("code").map_err(|_| workspace_unavailable())?,
                "name": row.try_get::<String, _>("name").map_err(|_| workspace_unavailable())?,
                "version": row.try_get::<i64, _>("version").map_err(|_| workspace_unavailable())?,
            }))
        })
        .collect()
}

pub fn form_readiness_value(
    configuration_json: &str,
    content: Option<&ContentRow>,
    media: Option<&MediaRow>,
) -> Result<serde_json::Value, BusinessError> {
    let parsed = refs(configuration_json)?;
    presentation_value(&parsed, content, media)
}

async fn form_readiness_rows(
    actor: &MarketingLeadActor,
    c: &mut PgConnection,
    configuration_json: &str,
) -> Result<serde_json::Value, BusinessError> {
    let parsed = refs(configuration_json)?;
    let mut unit = PgUnit::new(c);
    let content = match &parsed.content {
        Some((asset_id, version)) => {
            unit.content(&actor.company_id, asset_id, *version).await?
        }
        None => None,
    };
    let media = match &parsed.media {
        Some(publication_id) => {
            let (asset_id, _) = parsed
                .content
                .as_ref()
                .ok_or_else(workspace_unavailable)?;
            unit.media(&actor.company_id, publication_id, asset_id).await?
        }
        None => None,
    };
    presentation_value(&parsed, content.as_ref(), media.as_ref())
}

/// Owner-local [`MarketingWorkspacePorts`] preparation for the exact
/// GET workspace branch: the branches, campaign-summary, campaign
/// ledger and form-readiness slices run owner-locally on the caller's
/// connection (above); the cross-owner slices (Finance cost sources,
/// Files publications, commercial purchase envelope) delegate to the
/// optional composition ports and fail closed while unbound, exactly
/// like `UnboundWorkspacePorts`. `campaign_summary_enforced` is the
/// commerce enforcement mode the retained route reads per call;
/// composition supplies it from its package-mode resolution.
pub struct NativeR3WorkspacePorts {
    pub campaign_summary_enforced: bool,
    pub cost_sources: Option<Arc<dyn MarketingWorkspacePorts>>,
    pub form_readiness: Option<Arc<dyn MarketingWorkspacePorts>>,
    pub publications: Option<Arc<dyn MarketingWorkspacePorts>>,
    pub purchase_envelope: Option<Arc<dyn MarketingWorkspacePorts>>,
}

impl NativeR3WorkspacePorts {
    /// Owner-local slices run without delegates; cross-owner slices stay unbound.
    pub fn owner_local(campaign_summary_enforced: bool) -> Self {
        Self {
            campaign_summary_enforced,
            cost_sources: None,
            form_readiness: None,
            publications: None,
            purchase_envelope: None,
        }
    }
}

impl Default for NativeR3WorkspacePorts {
    fn default() -> Self {
        Self::owner_local(false)
    }
}

impl MarketingWorkspacePorts for NativeR3WorkspacePorts {
    fn branches<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<serde_json::Value>, BusinessError> {
        Box::pin(async move {
            branch_rows(actor, c)
                .await
                .map_err(PgTransactionError::Business)
        })
    }

    fn campaign_summary<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<serde_json::Value>, BusinessError> {
        let enforced = self.campaign_summary_enforced;
        Box::pin(async move {
            campaign_summary_rows(actor, enforced, c)
                .await
                .map_err(PgTransactionError::Business)
        })
    }

    fn campaigns<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<serde_json::Value>, BusinessError> {
        Box::pin(async move {
            campaign_rows(actor, c)
                .await
                .map_err(PgTransactionError::Business)
        })
    }

    fn cost_sources<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<serde_json::Value>, BusinessError> {
        match &self.cost_sources {
            Some(delegate) => {
                let delegate = delegate.clone();
                Box::pin(async move { delegate.cost_sources(actor, c).await })
            }
            None => Box::pin(async { Err(workspace_port_unbound().into()) }),
        }
    }

    fn form_readiness<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
        configuration_json: &'a str,
    ) -> PgWorkFuture<'a, serde_json::Value, BusinessError> {
        match &self.form_readiness {
            Some(delegate) => {
                let delegate = delegate.clone();
                Box::pin(async move { delegate.form_readiness(actor, c, configuration_json).await })
            }
            None => Box::pin(async move {
                form_readiness_rows(actor, c, configuration_json)
                    .await
                    .map_err(PgTransactionError::Business)
            }),
        }
    }

    fn publications<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
        asset_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<serde_json::Value>, BusinessError> {
        match &self.publications {
            Some(delegate) => {
                let delegate = delegate.clone();
                Box::pin(async move { delegate.publications(actor, c, asset_id).await })
            }
            None => Box::pin(async { Err(workspace_port_unbound().into()) }),
        }
    }

    fn purchase_envelope<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Option<MarketingPurchaseEnvelope>, BusinessError> {
        match &self.purchase_envelope {
            Some(delegate) => {
                let delegate = delegate.clone();
                Box::pin(async move { delegate.purchase_envelope(actor, c).await })
            }
            None => Box::pin(async { Err(workspace_port_unbound().into()) }),
        }
    }

    fn publications_readable(&self) -> bool {
        self.publications
            .as_ref()
            .is_some_and(|delegate| delegate.publications_readable())
    }
}

fn command_body<T: serde::de::DeserializeOwned>(
    body: &serde_json::Value,
) -> Result<T, BusinessError> {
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
                                &actor,
                                &candidate_id,
                                &input,
                                &key,
                                &mut repository,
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
                            review_asset(&actor, &asset_id, &input, &key, &mut repository, c, now)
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
                (1..=5).contains(&port.chars().count()) && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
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
    use erpx_commercial_server::public::purchases::current_package_catalogue;
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;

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

        let raw = "GET /api/v1/holdings/acme/marketing HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n";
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

    fn marketing_actor(permissions: &[&str]) -> MarketingLeadActor {
        MarketingLeadActor {
            user_id: "user-1".into(),
            company_id: "company-1".into(),
            branch_id: Some(RecordId::new("branch-1").expect("branch id")),
            department_id: Some(RecordId::new("department-1").expect("department id")),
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
    fn renumber_rewrites_question_placeholders_in_order() {
        assert_eq!(
            renumber_placeholders("SELECT * FROM t WHERE a=? AND (?::text IS NULL OR b=?)", 3)
                .unwrap(),
            "SELECT * FROM t WHERE a=$1 AND ($2::text IS NULL OR b=$3)"
        );
        assert_eq!(renumber_placeholders("SELECT 1", 0).unwrap(), "SELECT 1");
        assert_eq!(
            renumber_placeholders("SELECT * FROM t WHERE a=?", 2)
                .unwrap_err()
                .code,
            "MARKETING_WORKSPACE_UNAVAILABLE"
        );
    }

    #[test]
    fn crm_actor_mapping_mirrors_composition_actor_for() {
        let actor = marketing_actor(&["commerce.read", "commerce.sales", "pms.read"]);
        let (crm, department) = crm_actor_from_marketing_actor(&actor);
        assert_eq!(crm.user_id, "user-1");
        assert_eq!(crm.company_id, "company-1");
        assert!(crm.can_read);
        assert!(crm.can_sales);
        assert!(!crm.can_manage);
        assert!(crm.can_pms);
        assert!(!crm.can_support);
        assert!(crm.same_person_ids.is_empty());
        assert_eq!(department.as_deref(), Some("department-1"));
        let (direct, _) = DirectNativeR3CrmActorFactory.crm_actor(&actor).unwrap();
        assert_eq!(direct.user_id, crm.user_id);
        assert!(UnboundNativeR3CrmActorFactory.crm_actor(&actor).is_err());
    }

    #[test]
    fn admission_token_roundtrips_the_admitted_facts() {
        let admission = purchase_admission(&link_cost_scope("k1", "campaign-1"), true);
        let captured = CapturedSources {
            existing: Some("w-before".to_owned()),
            items: vec![("campaign", "campaign-1".to_owned(), "w-campaign".to_owned())],
        };
        let token = admission_token(&admission, json!({"witness": "w-1"}), &captured).unwrap();
        let (split, inner, split_captured) = split_admission_token(&token).unwrap();
        assert_eq!(split, admission);
        assert_eq!(inner, json!({"witness": "w-1"}));
        assert_eq!(split_captured.existing.as_deref(), Some("w-before"));
        assert_eq!(
            split_captured.items,
            vec![("campaign", "campaign-1".to_owned(), "w-campaign".to_owned())]
        );
        assert_eq!(
            split_admission_token(&json!({"token": {}}))
                .unwrap_err()
                .code,
            "MARKETING_SOURCE_INVALID"
        );
        let mut trimmed = token.clone();
        trimmed
            .as_object_mut()
            .expect("token object")
            .remove("sources");
        assert_eq!(
            split_admission_token(&trimmed).unwrap_err().code,
            "MARKETING_SOURCE_INVALID"
        );
    }

    #[test]
    fn source_witness_compares_fail_with_the_retained_changed_code() {
        require_existing_unchanged(Some("w-1"), "w-1").unwrap();
        require_existing_unchanged(None, "w-1").unwrap();
        let changed = require_existing_unchanged(Some("w-1"), "w-2").unwrap_err();
        assert_eq!(changed.code, "MARKETING_SOURCE_CHANGED");
        assert!(matches!(changed.kind, FailureKind::Conflict));
        assert_eq!(
            changed.message,
            "The original Marketing source changed before commit."
        );
        require_source_unchanged("w-1", "w-1").unwrap();
        let captured = require_source_unchanged("w-1", "w-2").unwrap_err();
        assert_eq!(captured.code, "MARKETING_SOURCE_CHANGED");
        assert_eq!(
            captured.message,
            "The captured Marketing source changed before commit."
        );
        assert_eq!(source_not_found().code, "MARKETING_SOURCE_NOT_FOUND");
        assert!(matches!(source_not_found().kind, FailureKind::NotFound));
        assert_eq!(
            purchase_source_kind("asset").unwrap(),
            RD_PURCHASE_SOURCE_ASSET
        );
        assert_eq!(
            purchase_source_kind("candidate").unwrap(),
            RD_PURCHASE_SOURCE_CANDIDATE
        );
        assert_eq!(
            purchase_source_kind("campaign").unwrap(),
            RD_PURCHASE_SOURCE_CAMPAIGN
        );
        assert_eq!(
            purchase_source_kind("campaign-cost").unwrap(),
            RD_PURCHASE_SOURCE_CAMPAIGN_COST
        );
        assert_eq!(
            purchase_source_kind("unknown").unwrap_err().code,
            "MARKETING_SOURCE_INVALID"
        );
    }

    #[test]
    fn workspace_ports_owner_local_defaults_fail_closed() {
        let ports = NativeR3WorkspacePorts::owner_local(true);
        assert!(ports.campaign_summary_enforced);
        assert!(ports.cost_sources.is_none());
        assert!(ports.form_readiness.is_none());
        assert!(ports.publications.is_none());
        assert!(ports.purchase_envelope.is_none());
        assert!(!ports.publications_readable());
        assert!(!NativeR3WorkspacePorts::default().campaign_summary_enforced);
        assert_eq!(
            workspace_port_unbound().code,
            "MARKETING_WORKSPACE_PORT_UNBOUND"
        );
    }

    fn readiness_content() -> ContentRow {
        ContentRow {
            id: "content-1".into(),
            version: 2,
            preview_json: "{\"headline\":\"Hi\",\"summary\":\"Hello\"}".into(),
        }
    }

    fn readiness_media() -> MediaRow {
        MediaRow {
            id: "publication-1".into(),
            alt_text: "Acme mark".into(),
            revision: 1,
            derivative_media_type: "image/webp".into(),
        }
    }

    #[test]
    fn workspace_form_readiness_fixtures_ready_blocked_and_malformed() {
        let config = "{\"consentRequired\":true,\"contentAssetId\":\"content-1\",\"contentVersion\":2,\"mediaPublicationId\":\"publication-1\"}";
        let ready = form_readiness_value(
            config,
            Some(&readiness_content()),
            Some(&readiness_media()),
        )
        .unwrap();
        assert_eq!(ready["ready"], true);
        assert_eq!(ready["blockers"], json!([]));
        assert_eq!(ready["content"]["id"], "content-1");
        assert_eq!(ready["content"]["headline"], "Hi");
        assert_eq!(ready["content"]["summary"], "Hello");
        assert_eq!(ready["media"]["altText"], "Acme mark");
        assert_eq!(ready["media"]["mediaType"], "image/webp");
        let no_content =
            form_readiness_value(config, None, Some(&readiness_media())).unwrap();
        assert_eq!(no_content["ready"], false);
        assert_eq!(
            no_content["blockers"],
            json!(["reviewed_content_unavailable"])
        );
        assert_eq!(no_content["content"], serde_json::Value::Null);
        let no_media =
            form_readiness_value(config, Some(&readiness_content()), None).unwrap();
        assert_eq!(
            no_media["blockers"],
            json!(["approved_creative_unavailable"])
        );
        assert_eq!(no_media["media"], serde_json::Value::Null);
        let neither = form_readiness_value(config, None, None).unwrap();
        assert_eq!(
            neither["blockers"],
            json!([
                "reviewed_content_unavailable",
                "approved_creative_unavailable"
            ])
        );
        let plain = form_readiness_value("{\"consentRequired\":true}", None, None).unwrap();
        assert_eq!(plain["ready"], true);
        assert_eq!(plain["blockers"], json!([]));
        assert_eq!(plain["content"], serde_json::Value::Null);
        assert_eq!(plain["media"], serde_json::Value::Null);
        for bad in [
            "{not-json",
            "{\"mediaPublicationId\":\"publication-1\"}",
            "{\"contentAssetId\":\"content-1\"}",
            "{\"contentAssetId\":\"content-1\",\"contentVersion\":0}",
        ] {
            assert_eq!(
                form_readiness_value(bad, None, None).unwrap_err().code,
                "MARKETING_PRESENTATION_INVALID"
            );
        }
    }

    #[test]
    fn workspace_form_readiness_sql_binds_actor_company() {
        use crate::adapters::native_public_presentation::postgres::{CONTENT_SQL, MEDIA_SQL};
        assert!(CONTENT_SQL.contains("company_id=$1 AND version=$3"));
        assert!(CONTENT_SQL.contains("kind='content' AND status='active'"));
        assert!(MEDIA_SQL.contains("p.company_id=$3"));
        assert!(MEDIA_SQL.contains("s.company_id=p.company_id"));
        assert!(MEDIA_SQL.contains("a.company_id=p.company_id"));
        assert!(MEDIA_SQL.contains("p.state='approved'"));
        assert!(MEDIA_SQL.contains("p.target_type='marketing_asset'"));
        assert!(MEDIA_SQL.contains("s.purpose_key='creative'"));
    }

    #[test]
    fn purchase_requests_mirror_the_retained_scopes() {
        let fresh = purchase_admission(&link_cost_scope("k1", "campaign-1"), false);
        let request = purchase_request(&fresh, PackageEnforcementMode::Enforced);
        assert_eq!(request.capabilities, vec!["sales.marketing".to_owned()]);
        assert_eq!(request.purpose, CapabilityPurpose::SettleExisting);
        assert_eq!(request.mode, PackageEnforcementMode::Enforced);

        let replayed = purchase_admission(&link_cost_scope("k1", "campaign-1"), true);
        assert_eq!(
            purchase_request(&replayed, PackageEnforcementMode::Enforced).purpose,
            CapabilityPurpose::History
        );

        let handoff = purchase_admission(&handoff_scope("candidate-1"), false);
        let request = purchase_request(&handoff, PackageEnforcementMode::Shadow);
        assert_eq!(
            request.capabilities,
            vec!["sales.crm".to_owned(), "sales.marketing".to_owned()]
        );
        assert_eq!(request.purpose, CapabilityPurpose::SettleExisting);

        let finance = finance_history_request(PackageEnforcementMode::Shadow);
        assert_eq!(finance.capabilities, vec!["finance.accounting".to_owned()]);
        assert_eq!(finance.purpose, CapabilityPurpose::History);
        assert_eq!(finance.mode, PackageEnforcementMode::Shadow);
    }

    #[test]
    fn inspector_rejects_a_token_it_never_retained() {
        let inspector = PgNativeR3PurchaseInspector::new(
            HoldingId::new("holding-1").expect("holding id"),
            Arc::new(current_package_catalogue().expect("catalogue")),
            PackageEnforcementMode::Enforced,
        );
        assert_eq!(
            inspector
                .take("never-issued")
                .err()
                .expect("unknown token")
                .code,
            "MARKETING_SOURCE_INVALID"
        );
    }

    use crate::adapters::marketing_workspace::MarketingWorkspaceActorFuture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };

    struct FixedClock;

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(1_000)
        }
    }

    struct FixtureResolver(MarketingLeadActor);

    impl MarketingWorkspaceActorResolver for FixtureResolver {
        fn resolve<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
            _now: TimestampMillis,
        ) -> MarketingWorkspaceActorFuture<'a> {
            let actor = self.0.clone();
            Box::pin(async move { Ok(actor) })
        }
    }

    fn lazy_pool() -> DatabasePool {
        let config = DatabaseConfig::from_url("postgres://127.0.0.1:1/erpx").unwrap();
        connect_pool_lazy(&config, PoolLimits::default()).unwrap()
    }

    fn owner_bound_backend() -> PgNativeR3MarketingBackend {
        PgNativeR3MarketingBackend::with_owner_ports(
            lazy_pool(),
            Arc::new(FixedClock),
            Arc::new(FixtureResolver(marketing_actor(&[
                "records.write",
                "finance.read",
            ]))),
            HoldingId::new("holding-1").expect("holding id"),
            Arc::new(current_package_catalogue().expect("catalogue")),
            PackageEnforcementMode::Enforced,
        )
    }

    #[tokio::test]
    async fn owner_ports_backend_binds_direct_crm_factory() {
        let actor = marketing_actor(&["records.write"]);
        let backend = owner_bound_backend();
        let (crm, department) = backend
            .crm_factory
            .crm_actor(&actor)
            .expect("direct CRM actor factory is bound");
        assert_eq!(crm.company_id, "company-1");
        assert_eq!(department.as_deref(), Some("department-1"));
        let closed = PgNativeR3MarketingBackend::fail_closed(lazy_pool(), Arc::new(FixedClock));
        assert_eq!(
            closed.crm_factory.crm_actor(&actor).unwrap_err().code,
            "MARKETING_CRM_ACTOR_UNBOUND"
        );
    }

    #[tokio::test]
    async fn fail_closed_backend_rejects_link_cost_and_handoff_before_pool() {
        let backend =
            PgNativeR3MarketingBackend::fail_closed(lazy_pool(), Arc::new(FixedClock));
        let headers = HeaderMap::new();
        let key = CommandKey::new("owner-ports-key-1").expect("command key");
        let body = json!({
            "campaignId": "campaign-1",
            "journalLineId": "journal-1",
            "evidence": "Spring spend evidence"
        });
        let error = backend
            .link_campaign_cost(MarketingCommandHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                key: &key,
                body: &body,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "MARKETING_WORKSPACE_ACTOR_UNBOUND");
        let body = json!({
            "action": "handoff",
            "expectedVersion": 1,
            "reason": "Consent reviewed",
            "dueDate": "2026-03-08"
        });
        let error = backend
            .handoff_candidate(MarketingLeadCommandHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                candidate_id: "candidate-1",
                key: &key,
                body: &body,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "MARKETING_WORKSPACE_ACTOR_UNBOUND");
    }

    #[tokio::test]
    async fn owner_ports_backend_rejects_non_handoff_action_before_pool() {
        let backend = owner_bound_backend();
        let headers = HeaderMap::new();
        let key = CommandKey::new("owner-ports-key-1").expect("command key");
        let body = json!({
            "action": "record-engagement",
            "expectedVersion": 1,
            "reason": "Opened the follow-up"
        });
        let error = backend
            .handoff_candidate(MarketingLeadCommandHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                candidate_id: "candidate-1",
                key: &key,
                body: &body,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "MARKETING_COMMAND_NOT_NATIVE");
    }

    #[tokio::test]
    async fn owner_ports_backend_link_cost_reaches_persistence_boundary() {
        let backend = owner_bound_backend();
        let headers = HeaderMap::new();
        let key = CommandKey::new("owner-ports-key-1").expect("command key");
        let body = json!({
            "campaignId": "campaign-1",
            "journalLineId": "journal-1",
            "evidence": "Spring spend evidence"
        });
        let error = backend
            .link_campaign_cost(MarketingCommandHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                key: &key,
                body: &body,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "MARKETING_COMMAND_UNAVAILABLE");
        assert!(matches!(error.kind, FailureKind::Unavailable));
    }
}
