//! Native Marketing campaign/attribution assembly. Current Account/Holding
//! authority remains with the selected coordinator; owner ports supply the
//! campaign ledger, attribution summary and package entitlement facts.
use crate::business_http::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseInspection, PurchaseRequest, PurchaseWitness, current_package_catalogue,
    lock_commercial_authority_sources,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_marketing_server::public::campaign_attribution_http::{
    MarketingCampaignHttpBackend, MarketingCampaignHttpFuture, MarketingCampaignHttpReadRequest,
    MarketingCampaignHttpResponse,
};
use erpx_marketing_server::public::lead_candidate::{
    MarketingAssetCreateInput, MarketingAssetReviewInput, MarketingCampaignCreateInput,
    MarketingCommandReceipt, MarketingLeadActionInput, MarketingLeadActor,
    MarketingLeadCandidateInput, PgMarketingLead, asset_profiles,
    create_asset as create_marketing_asset, create_campaign as create_marketing_campaign,
    create_candidate as create_marketing_candidate, handoff_candidate_on_connection, lead_detail,
    record_engagement as record_marketing_engagement, review_asset as review_marketing_asset,
};
use erpx_marketing_server::public::feature_engagement::{
    EngagementTimelineHttpBackend, EngagementTimelineHttpFuture, EngagementTimelineHttpRequest,
    EngagementTimelineHttpResponse, EngagementTimelineQuery, RecordEngagementHttpFuture,
    RecordEngagementHttpRequest, RecordEngagementHttpResponse,
    engagement_timeline as read_engagement_timeline,
};
use erpx_marketing_server::public::lead_candidate_command_http::{
    MarketingAssetReviewHttpRequest, MarketingCommandHttpRequest, MarketingLeadCommandHttpBackend,
    MarketingLeadCommandHttpFuture, MarketingLeadCommandHttpRequest,
};
use erpx_marketing_server::public::lead_candidate_http::{
    MarketingLeadHttpBackend, MarketingLeadHttpFuture, MarketingLeadHttpReadRequest,
    MarketingLeadHttpResponse,
};
use erpx_marketing_server::public::link_cost::{
    LINK_COST_OPERATION, CampaignCostLink, PgMarketingFinanceLinkGuard,
    campaign_cost_link_command, link_campaign_cost_on_connection,
};
use erpx_marketing_server::public::native_commit_postgres::PgMarketingCostLinkCommitPort;
use erpx_marketing_server::public::marketing_route_http::{
    MarketingWorkspaceHttpBackend, MarketingWorkspaceHttpFuture, MarketingWorkspaceHttpRequest,
    MarketingWorkspaceHttpResponse,
};
use erpx_marketing_server::public::marketing_workspace::{
    MarketingPurchaseEnvelope, MarketingWorkspacePorts, workspace as read_marketing_workspace,
};
use erpx_marketing_server::public::native_r3_marketing::{
    NativeR3WorkspacePorts, crm_actor_from_marketing_actor, link_cost_envelope,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::BTreeSet;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MARKETING_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_UNAVAILABLE",
        "The Marketing workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct MarketingSources;

impl HoldingWorkSourcePreparation for MarketingSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c)
                .await
                .map_err(business)?;
            Ok(())
        })
    }
}

#[derive(Clone)]
pub struct MarketingConfiguration {
    holding: HoldingId,
    companies: Arc<BTreeSet<CompanyId>>,
}

impl MarketingConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self {
            holding,
            companies: Arc::new(BTreeSet::from([company])),
        }
    }

    pub fn with_companies(holding: HoldingId, companies: BTreeSet<CompanyId>) -> Self {
        Self {
            holding,
            companies: Arc::new(companies),
        }
    }

    pub fn holding(&self) -> &HoldingId {
        &self.holding
    }

    pub fn companies(&self) -> &BTreeSet<CompanyId> {
        &self.companies
    }

    pub fn company(&self) -> Option<&CompanyId> {
        (self.companies.len() == 1)
            .then(|| self.companies.first())
            .flatten()
    }

    pub fn allows(&self, holding: &HoldingId, company: &CompanyId) -> bool {
        &self.holding == holding && self.companies.contains(company)
    }

    fn resolve_read(
        &self,
        headers: &HeaderMap,
        branch: Option<String>,
        department: Option<String>,
    ) -> Result<HoldingWorkspaceRequest, BusinessError> {
        let captured =
            CapturedHoldingMutation::capture(headers, branch.clone(), department.clone());
        if let Ok(request) = captured.resolve_rendered_read() {
            return if self.companies.contains(&request.company_id) {
                Ok(request)
            } else {
                Err(scope())
            };
        }
        let Some(company) = self.company() else {
            return Err(scope());
        };
        CapturedHoldingMutation::capture(headers, branch, department).resolve_read(company.clone())
    }

    fn resolve_command(
        &self,
        headers: &HeaderMap,
        branch: Option<String>,
        department: Option<String>,
    ) -> Result<HoldingWorkspaceRequest, BusinessError> {
        let request = CapturedHoldingMutation::capture(headers, branch, department).resolve()?;
        if !self.allows(self.holding(), &request.company_id) {
            return Err(scope());
        }
        Ok(request)
    }
}

pub(crate) fn marketing_actor(
    current: &AuthorizedWorkContext,
) -> Result<MarketingLeadActor, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    Ok(MarketingLeadActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: Some(assignment.role.clone()),
        authority_revision: Some(selected.revision()),
        assignment_version: Some(assignment.version),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        expires_at: current.expires_at(),
    })
}

fn source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MARKETING_SOURCE_CHANGED",
        "The original Marketing source changed before the command completed.",
    )
}

fn source_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "MARKETING_SOURCE_NOT_FOUND",
        "The original Marketing source is unavailable in this workspace.",
    )
}

/// Same-unit purchase admission for one Marketing command. `purpose` selects
/// new-work, settle-existing or replay history admission.
async fn marketing_purchase_witness(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    purpose: CapabilityPurpose,
    now: TimestampMillis,
) -> Result<PurchaseWitness, Error> {
    let mut purchases =
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, catalogue);
    let inspection = purchases
        .inspect(
            &PurchaseRequest {
                capabilities: vec!["sales.marketing".into()],
                purpose,
                mode: PackageEnforcementMode::Enforced,
            },
            now,
        )
        .await
        .map_err(business)?;
    let witness = inspection.witness.clone();
    inspection.require_allowed()?;
    Ok(witness)
}

/// Revalidate the same-unit purchase witness after the owner command so the
/// command cannot commit on stale admission facts.
async fn revalidate_marketing_purchase(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    witness: &PurchaseWitness,
    now: TimestampMillis,
) -> Result<(), Error> {
    PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, catalogue)
        .revalidate(witness, now)
        .await
        .map_err(business)?
        .require_allowed()?;
    Ok(())
}

/// Anonymous public-form submission backend: the owner submit runs on the
/// caller's connection inside one serializable Holding unit, bracketed by
/// same-unit purchase admission (new-work, or history admission on receipt
/// replay) and revalidation — mirroring the authenticated Marketing
/// commands. Replaces the bare pool-backed `PgBackend`, which performed no
/// package admission.
pub struct WitnessedPublicSubmissionBackend {
    pool: DatabasePool,
    holding: HoldingId,
    company: CompanyId,
}

impl WitnessedPublicSubmissionBackend {
    pub fn new(pool: DatabasePool, holding: HoldingId, company: CompanyId) -> Self {
        Self {
            pool,
            holding,
            company,
        }
    }
}

impl erpx_marketing_server::public::public_submission::Backend
    for WitnessedPublicSubmissionBackend
{
    fn submit<'a>(
        &'a self,
        request: erpx_marketing_server::public::public_submission::SubmissionRequest<'a>,
    ) -> erpx_marketing_server::public::public_submission::SubmissionFuture<'a> {
        use erpx_marketing_server::public::public_submission::{Request, submit_on_connection};
        let application = Request {
            form_id: request.form_id.to_owned(),
            versioned: request.versioned,
            key: request.key.to_owned(),
            ip: request.ip.to_owned(),
            body: request.body.clone(),
        };
        let now_ms = request.now_ms;
        let pool = self.pool.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        Box::pin(async move {
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let application = application.clone();
                    let holding = holding.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        let catalogue =
                            current_package_catalogue().map_err(PgTransactionError::Business)?;
                        let now = TimestampMillis::new(now_ms);
                        // Company binding (R31): the witness is keyed on the
                        // mount-bound company, but the owner derives company
                        // from the form row. Refuse cross-company form ids
                        // with the owner's FORM_NOT_FOUND before admission.
                        let form_company = sqlx::query_scalar::<_, String>(
                            "SELECT company_id::text FROM marketing_assets \
                             WHERE id=$1 AND kind='form'",
                        )
                        .bind(&application.form_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|error| PgTransactionError::Persistence(error.into()))?;
                        if form_company.as_deref() != Some(company.as_str()) {
                            return Err(PgTransactionError::Business(BusinessError::new(
                                FailureKind::NotFound,
                                "FORM_NOT_FOUND",
                                "Form not found.",
                            )));
                        }
                        let replayed = sqlx::query_scalar::<_, bool>(
                            "SELECT EXISTS(SELECT 1 FROM marketing_public_receipts receipt \
                             JOIN marketing_lead_candidates candidate \
                             ON candidate.id=receipt.candidate_id \
                             WHERE receipt.key=$1 AND candidate.company_id=$2)",
                        )
                        .bind(&application.key)
                        .bind(company.as_str())
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|error| PgTransactionError::Persistence(error.into()))?;
                        let purpose = if replayed {
                            CapabilityPurpose::History
                        } else {
                            CapabilityPurpose::NewWork
                        };
                        let witness = marketing_purchase_witness(
                            connection, &holding, &company, &catalogue, purpose, now,
                        )
                        .await?;
                        let receipt = submit_on_connection(connection, &application, now_ms)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        revalidate_marketing_purchase(
                            connection, &holding, &company, &catalogue, &witness, now,
                        )
                        .await?;
                        Ok(receipt)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

/// Anonymous public-form presentation backend: the owner load runs on the
/// caller's connection inside one Holding unit, bracketed by same-unit
/// purchase admission (new-work) — mirroring
/// `WitnessedPublicSubmissionBackend` and the retired TypeScript
/// `checkPurchasedCapability` in `loadPublicMarketingForm`. The bare
/// pool-backed `PgBackend` performs no admission.
pub struct WitnessedPublicPresentationBackend {
    pool: DatabasePool,
    holding: HoldingId,
    company: CompanyId,
}

impl WitnessedPublicPresentationBackend {
    pub fn new(pool: DatabasePool, holding: HoldingId, company: CompanyId) -> Self {
        Self {
            pool,
            holding,
            company,
        }
    }
}

impl erpx_marketing_server::public::public_presentation::Backend
    for WitnessedPublicPresentationBackend
{
    fn presentation<'a>(
        &'a self,
        form_id: &'a str,
    ) -> erpx_marketing_server::public::public_presentation::PresentationFuture<'a> {
        use erpx_marketing_server::public::public_presentation::load_on_connection;
        let form_id = form_id.to_owned();
        let pool = self.pool.clone();
        let holding = self.holding.clone();
        let company = self.company.clone();
        Box::pin(async move {
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let form_id = form_id.clone();
                    Box::pin(async move {
                        let catalogue =
                            current_package_catalogue().map_err(PgTransactionError::Business)?;
                        let now_ms = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_millis() as i64)
                            .unwrap_or(0);
                        let now = TimestampMillis::new(now_ms);
                        // Company binding: the mount is keyed on the
                        // configured company, but the owner derives company
                        // from the form row. Refuse cross-company form ids
                        // with the presentation owner's NOT_FOUND.
                        let form_company = sqlx::query_scalar::<_, String>(
                            "SELECT company_id::text FROM marketing_assets \
                             WHERE id=$1 AND kind='form'",
                        )
                        .bind(&form_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|error| PgTransactionError::Persistence(error.into()))?;
                        if form_company.as_deref() != Some(company.as_str()) {
                            return Err(PgTransactionError::Business(BusinessError::new(
                                FailureKind::NotFound,
                                "NOT_FOUND",
                                "Not found.",
                            )));
                        }
                        let witness = marketing_purchase_witness(
                            connection,
                            &holding,
                            &company,
                            &catalogue,
                            CapabilityPurpose::NewWork,
                            now,
                        )
                        .await?;
                        let value = load_on_connection(connection, &form_id)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        revalidate_marketing_purchase(
                            connection, &holding, &company, &catalogue, &witness, now,
                        )
                        .await?;
                        Ok(value)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

const CANDIDATE_SOURCE_WITNESS_SQL: &str = "SELECT (to_jsonb(candidate) - 'status' - 'crm_lead_id' - 'reviewed_by' - 'version' - 'updated_at')::text \
     FROM marketing_lead_candidates candidate \
     WHERE candidate.id=$1 AND candidate.company_id=$2 \
     AND ($3::text IS NULL OR candidate.branch_id=$3) \
     AND ($4::text IS NULL OR candidate.department_id=$4)";

fn store_witness(
    slot: &std::sync::Mutex<Option<PurchaseWitness>>,
    witness: &PurchaseWitness,
) -> Result<(), BusinessError> {
    *slot.lock().map_err(|_| unavailable())? = Some(witness.clone());
    Ok(())
}

fn take_witness(
    slot: &std::sync::Mutex<Option<PurchaseWitness>>,
) -> Result<Option<PurchaseWitness>, BusinessError> {
    Ok(slot.lock().map_err(|_| unavailable())?.take())
}

fn sealed_permission(actor: &MarketingLeadActor, permission: &str) -> bool {
    actor.permissions.iter().any(|value| value == permission)
}

async fn candidate_source_witness(
    connection: &mut PgConnection,
    actor: &MarketingLeadActor,
    candidate_id: &str,
) -> Result<String, Error> {
    let branch = actor.branch_id.as_ref().map(|value| value.as_str());
    let department = actor.department_id.as_ref().map(|value| value.as_str());
    sqlx::query_scalar(CANDIDATE_SOURCE_WITNESS_SQL)
    .bind(candidate_id)
    .bind(&actor.company_id)
    .bind(branch)
    .bind(department)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| source_not_found().into())
}

/// Development package switch, identical to the retained TypeScript reader
/// and to `crm.rs::purchase_mode`. Invalid values and non-local enforcement
/// fail closed; disabled keeps the Marketing read unguarded.
fn purchase_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let raw = std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
        .unwrap_or_else(|_| "disabled".to_owned());
    let mode = match raw.as_str() {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

fn finance_permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MARKETING_FINANCE_PERMISSION_REQUIRED",
        "Your selected role does not grant Marketing finance access.",
    )
}

async fn campaign_source_witness(
    connection: &mut PgConnection,
    actor: &MarketingLeadActor,
    campaign_id: &str,
) -> Result<String, Error> {
    sqlx::query_scalar(
        "SELECT to_jsonb(campaign)::text FROM marketing_campaigns campaign \
         WHERE campaign.id=$1 AND campaign.company_id=$2",
    )
    .bind(campaign_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| source_not_found().into())
}

fn handoff_not_eligible() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MARKETING_HANDOFF_NOT_ELIGIBLE",
        "This candidate cannot be handed off from the current workspace.",
    )
}

fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "The Marketing addon or retained history is required.",
    )
}

struct CapabilityFlags {
    witness: PurchaseWitness,
    history: bool,
    new_work: bool,
    settle: bool,
    revision: String,
}

/// Per-purpose purchase flags for one capability from real same-unit
/// inspections (mirrors TS `readPurchasedAccesses` projection).
async fn capability_flags(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    capability: &str,
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<CapabilityFlags, BusinessError> {
    let catalogue = current_package_catalogue()?;
    let mut reader =
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue);
    let request = |purpose| PurchaseRequest {
        capabilities: vec![capability.to_owned()],
        purpose,
        mode,
    };
    let history = reader
        .inspect(&request(CapabilityPurpose::History), now)
        .await
        .map_err(business)?;
    let new_work = reader
        .inspect(&request(CapabilityPurpose::NewWork), now)
        .await
        .map_err(business)?;
    let settle = reader
        .inspect(&request(CapabilityPurpose::SettleExisting), now)
        .await
        .map_err(business)?;
    let allowed = |inspection: &PurchaseInspection| {
        inspection
            .access
            .iter()
            .find(|access| access.capability == capability)
            .is_some_and(|access| access.allowed_by_mode)
    };
    Ok(CapabilityFlags {
        witness: history.witness.clone(),
        history: allowed(&history),
        new_work: allowed(&new_work),
        settle: allowed(&settle),
        revision: history.revision.clone(),
    })
}

fn renumbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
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
    out
}

/// Composition finance/purchase delegate for the Marketing workspace
/// ports. `purchase_envelope` mirrors the retained route: disabled
/// enforcement yields no envelope fields, otherwise the Marketing
/// history flag gates the read and `costHistory` is the Finance
/// accounting history for a currently finance-authorized actor. The
/// history witness is retained for same-unit revalidation after the
/// owner workspace read. `cost_sources` runs the approved Finance
/// read plan on the caller's connection for the actor's Company, and
/// stays empty without Finance history, as the retained route does.
struct MarketingWorkspaceFinancePort {
    holding: HoldingId,
    company: CompanyId,
    now: TimestampMillis,
    witness: Arc<std::sync::Mutex<Option<PurchaseWitness>>>,
    finance_witness: Arc<std::sync::Mutex<Option<PurchaseWitness>>>,
}

impl MarketingWorkspacePorts for MarketingWorkspaceFinancePort {
    fn purchase_envelope<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Option<MarketingPurchaseEnvelope>, BusinessError> {
        Box::pin(async move {
            let mode = purchase_mode()?;
            if mode == PackageEnforcementMode::Disabled {
                return Ok(None);
            }
            let flags = capability_flags(
                c,
                &self.holding,
                &self.company,
                "sales.marketing",
                mode,
                self.now,
            )
            .await?;
            if !flags.history {
                return Err(package_required().into());
            }
            store_witness(&self.witness, &flags.witness)?;
            let has = |permission: &str| sealed_permission(actor, permission);
            let cost_history = if has("finance.read")
                && handoff_assignment_allowed(c, actor, "finance.read")
                    .await
                    .map_err(business)?
            {
                let finance = capability_flags(
                    c,
                    &self.holding,
                    &self.company,
                    "finance.accounting",
                    mode,
                    self.now,
                )
                .await?;
                store_witness(&self.finance_witness, &finance.witness)?;
                finance.history
            } else {
                false
            };
            Ok(Some(MarketingPurchaseEnvelope {
                purchase: serde_json::json!({
                    "newWork": flags.new_work,
                    "settleExisting": flags.settle,
                    "history": flags.history,
                    "revision": flags.revision,
                }),
                can_write: has("records.write"),
                cost_history: serde_json::json!(cost_history),
            }))
        })
    }

    fn cost_sources<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        Box::pin(async move {
            if !sealed_permission(actor, "finance.read")
                || !handoff_assignment_allowed(c, actor, "finance.read")
                    .await
                    .map_err(business)?
            {
                return Ok(Vec::new());
            }
            let mode = purchase_mode()?;
            if mode != PackageEnforcementMode::Disabled {
                let finance = capability_flags(
                    c,
                    &self.holding,
                    &self.company,
                    "finance.accounting",
                    mode,
                    self.now,
                )
                .await?;
                store_witness(&self.finance_witness, &finance.witness)?;
                if !finance.history {
                    return Ok(Vec::new());
                }
            }
            let statement = erpx_finance_server::public::native_finance_read::read_statement(
                "finance_rd_marketing_expense_sources",
            )
            .ok_or_else(|| PgTransactionError::Business(unavailable()))?;
            let sql = format!(
                "SELECT to_jsonb(source) FROM ({}) source",
                renumbered(statement.sql)
            );
            let rows = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(&actor.company_id)
                .fetch_all(&mut *c)
                .await
                .map_err(|error| PgTransactionError::Persistence(error.into()))?;
            Ok(rows)
        })
    }

    fn publications<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
        asset_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        Box::pin(async move {
            let rows = sqlx::query_scalar::<_, Value>(
                "SELECT to_jsonb(publication) FROM (\
                 SELECT id,source_link_id,target_type,target_id,derivative_media_type,\
                 derivative_checksum_sha256,derivative_bytes,alt_text,ordinal,revision,state,\
                 created_by,created_at,approved_by,approved_at,revoked_by,revoked_at,\
                 revocation_reason FROM attachment_publications publication \
                 WHERE company_id=$1 AND target_type='marketing_asset' AND target_id=$2 \
                 AND state='approved' \
                 AND EXISTS(SELECT 1 FROM attachment_links link \
                 JOIN attachment_sets set_row ON set_row.id=link.set_id \
                 WHERE link.id=publication.source_link_id \
                 AND set_row.company_id=publication.company_id)) publication \
                 ORDER BY publication.ordinal,publication.revision,publication.id",
            )
            .bind(&actor.company_id)
            .bind(asset_id)
            .fetch_all(&mut *c)
            .await
            .map_err(|error| PgTransactionError::Persistence(error.into()))?;
            Ok(rows)
        })
    }

    fn publications_readable(&self) -> bool {
        erpx_files_server::public::attachment_features::attachments_v2_readable()
    }
}

/// Same-unit handoff assignment guard, mirroring the TS read-plan SQL
/// (`marketing-scope-handoff-*`): assignment row still current for the
/// actor's user/role/company/scope and the role allows the permission.
async fn handoff_assignment_allowed(
    connection: &mut PgConnection,
    actor: &MarketingLeadActor,
    permission: &str,
) -> Result<bool, Error> {
    let Some(role) = actor.role.as_deref() else {
        return Ok(false);
    };
    let branch = actor.branch_id.as_ref().map(|value| value.as_str());
    let department = actor.department_id.as_ref().map(|value| value.as_str());
    let allowed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 AND g.company_id=$4 \
         AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND iam_role_allows(g.role,g.company_id,$7) \
         AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=$5 OR g.scope_kind='department' AND g.scope_node_id=$6))",
    )
    .bind(&actor.assignment_id)
    .bind(&actor.user_id)
    .bind(role)
    .bind(&actor.company_id)
    .bind(branch)
    .bind(department)
    .bind(permission)
    .fetch_one(&mut *connection)
    .await?;
    Ok(allowed)
}

async fn command_replayed(
    connection: &mut PgConnection,
    key: &CommandKey,
    actor: &MarketingLeadActor,
    operation: &str,
    record_id: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM command_receipts receipt \
         WHERE receipt.command_id=$1 AND receipt.operation=$2 \
         AND receipt.record_id=$3 AND receipt.actor_id=$4 \
         AND receipt.authority_json::jsonb->>'companyId'=$5)",
    )
    .bind(key.as_str())
    .bind(operation)
    .bind(record_id)
    .bind(&actor.user_id)
    .bind(&actor.company_id)
    .fetch_one(&mut *connection)
    .await?)
}

/// Witness of the Company's other Marketing campaigns. Campaign creation is
/// append-only (`marketing_campaigns` has no update path), so an unchanged set
/// outside the new deterministic id proves no concurrent campaign command
/// interleaved with this one.
async fn campaign_set_witness(
    connection: &mut PgConnection,
    actor: &MarketingLeadActor,
    created_id: &str,
) -> Result<String, Error> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(jsonb_build_array(campaign.id, campaign.code, campaign.name) ORDER BY campaign.id), '[]'::jsonb)::text \
         FROM marketing_campaigns campaign \
         WHERE campaign.company_id=$1 AND campaign.id<>$2",
    )
    .bind(&actor.company_id)
    .bind(created_id)
    .fetch_one(&mut *connection)
    .await?)
}

/// Witness of the Company's other Marketing assets. Asset creation only
/// appends, and the retention guard rejects edits to the source columns, so an
/// unchanged identity/version/status set outside the new deterministic id
/// proves no concurrent asset command interleaved with this one.
async fn asset_set_witness(
    connection: &mut PgConnection,
    actor: &MarketingLeadActor,
    created_id: &str,
) -> Result<String, Error> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(jsonb_build_array(asset.id, asset.version, asset.status) ORDER BY asset.id), '[]'::jsonb)::text \
         FROM marketing_assets asset \
         WHERE asset.company_id=$1 AND asset.id<>$2",
    )
    .bind(&actor.company_id)
    .bind(created_id)
    .fetch_one(&mut *connection)
    .await?)
}

/// Exact approved form source consumed by candidate capture, mirroring the
/// owner read (`kind='form'`, `status='active'`, exact version). A missing form
/// stays `None` so the owner use case keeps its own `MARKETING_FORM_NOT_READY`
/// denial instead of this witness inventing a different error.
async fn candidate_form_witness(
    connection: &mut PgConnection,
    actor: &MarketingLeadActor,
    form_id: &str,
    form_version: i64,
) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT configuration_json FROM marketing_assets \
         WHERE id=$1 AND company_id=$2 AND kind='form' AND status='active' AND version=$3",
    )
    .bind(form_id)
    .bind(&actor.company_id)
    .bind(form_version)
    .fetch_optional(&mut *connection)
    .await?)
}

/// Witness of the immutable Marketing asset source reviewed by activate,
/// reject or retire. Status, reviewer, version and update time are the only
/// mutable columns and are intentionally excluded.
async fn asset_source_witness(
    connection: &mut PgConnection,
    actor: &MarketingLeadActor,
    asset_id: &str,
) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT (to_jsonb(asset) - 'status' - 'reviewed_by' - 'version' - 'updated_at')::text \
         FROM marketing_assets asset \
         WHERE asset.id=$1 AND asset.company_id=$2",
    )
    .bind(asset_id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *connection)
    .await?)
}

fn context(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    serde_json::json!({
        "userId": current.user_id().as_str(),
        "holdingId": current.holding_id().as_str(),
        "companyId": workspace.company_id.as_str(),
        "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
        "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
        "branchSlug": workspace.branch_slug,
        "departmentSlug": workspace.department_slug,
        "assignmentId": assignment.id.as_str(),
        "assignmentVersion": assignment.version,
        "revision": selected.revision(),
        "role": assignment.role,
        "assignmentScopeKind": match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        },
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

pub struct MarketingService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: MarketingConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> MarketingService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: MarketingConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> Option<&CompanyId> {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.read".into(),
            module: Some("marketing".into()),
            destination: "marketing".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let configuration = self.configuration.clone();
        move || {
            let mut request = input()?;
            if !configuration.allows(configuration.holding(), &request.company_id) {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    fn write_access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "records.write".into(),
            module: Some("marketing".into()),
            destination: "marketing".into(),
            api: true,
        }
    }

    fn command_input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let configuration = self.configuration.clone();
        move || {
            let mut request = input()?;
            if !configuration.allows(configuration.holding(), &request.company_id) {
                return Err(scope());
            }
            request.mutation = true;
            Ok(request)
        }
    }

    /// Record one native Marketing engagement event. The current Account
    /// session, selected Company/branch/department, current IAM, purchase
    /// admission, source witness, owner version guard, receipt and history stay
    /// in one serializable Holding transaction.
    pub async fn record_engagement<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        candidate_id: String,
        key: CommandKey,
        action: MarketingLeadActionInput,
    ) -> Result<MarketingCommandReceipt, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::write_access(),
                MarketingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let candidate_id = candidate_id.clone();
                    let key = key.clone();
                    let action = action.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        if !configuration.allows(current.holding_id(), &company) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let actor = marketing_actor(current)?;
                        let now = clock.now();
                        let catalogue = current_package_catalogue()?;
                        let replayed = command_replayed(
                            connection,
                            &key,
                            &actor,
                            "marketing.candidate.engagement",
                            &candidate_id,
                        )
                        .await?;
                        let purpose = if replayed {
                            CapabilityPurpose::History
                        } else {
                            CapabilityPurpose::SettleExisting
                        };
                        let witness = {
                            let mut purchases = PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                connection,
                                &catalogue,
                            );
                            let inspection = purchases
                                .inspect(
                                    &PurchaseRequest {
                                        capabilities: vec!["sales.marketing".into()],
                                        purpose,
                                        mode: PackageEnforcementMode::Enforced,
                                    },
                                    now,
                                )
                                .await
                                .map_err(business)?;
                            let witness = inspection.witness.clone();
                            inspection.require_allowed()?;
                            witness
                        };
                        let before =
                            candidate_source_witness(connection, &actor, &candidate_id).await?;
                        let receipt = record_marketing_engagement(
                            &actor,
                            &candidate_id,
                            &action,
                            key.as_str(),
                            &mut PgMarketingLead,
                            connection,
                            now,
                        )
                        .await
                        .map_err(business)?;
                        let after =
                            candidate_source_witness(connection, &actor, &candidate_id).await?;
                        if before != after {
                            return Err(source_changed().into());
                        }
                        PgCompanyPurchaseReader::new(
                            holding.clone(),
                            company.clone(),
                            connection,
                            &catalogue,
                        )
                        .revalidate(&witness, now)
                        .await
                        .map_err(business)?
                        .require_allowed()?;
                        Ok(receipt)
                    })
                },
            )
            .await
    }

    pub async fn handoff_candidate<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        candidate_id: String,
        key: CommandKey,
        action: MarketingLeadActionInput,
    ) -> Result<MarketingCommandReceipt, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::write_access(),
                MarketingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let candidate_id = candidate_id.clone();
                    let key = key.clone();
                    let action = action.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        if !configuration.allows(current.holding_id(), &company) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let actor = marketing_actor(current)?;
                        let now = clock.now();
                        let catalogue = current_package_catalogue()?;
                        let replayed = command_replayed(
                            connection,
                            &key,
                            &actor,
                            "marketing.candidate.handoff",
                            &candidate_id,
                        )
                        .await?;
                        let purpose = if replayed {
                            CapabilityPurpose::History
                        } else {
                            CapabilityPurpose::SettleExisting
                        };
                        let witness = {
                            let mut purchases = PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                connection,
                                &catalogue,
                            );
                            let inspection = purchases
                                .inspect(
                                    &PurchaseRequest {
                                        capabilities: vec![
                                            "sales.marketing".into(),
                                            "sales.crm".into(),
                                        ],
                                        purpose,
                                        mode: PackageEnforcementMode::Enforced,
                                    },
                                    now,
                                )
                                .await
                                .map_err(business)?;
                            let witness = inspection.witness.clone();
                            inspection.require_allowed()?;
                            witness
                        };
                        let has = |permission: &str| {
                            actor.permissions.iter().any(|value| value == permission)
                        };
                        let sales = has("commerce.read")
                            && has("commerce.sales")
                            && handoff_assignment_allowed(
                                connection,
                                &actor,
                                "commerce.read",
                            )
                            .await
                            .map_err(business)?
                            && handoff_assignment_allowed(
                                connection,
                                &actor,
                                "commerce.sales",
                            )
                            .await
                            .map_err(business)?;
                        if !sales {
                            return Err(handoff_not_eligible().into());
                        }
                        let before =
                            candidate_source_witness(connection, &actor, &candidate_id).await?;
                        let (crm_actor, department_id) = crm_actor_from_marketing_actor(&actor);
                        let receipt = handoff_candidate_on_connection(
                            &actor,
                            &candidate_id,
                            &action,
                            key.as_str(),
                            &mut PgMarketingLead,
                            crm_actor,
                            department_id,
                            connection,
                            now,
                        )
                        .await?;
                        let after =
                            candidate_source_witness(connection, &actor, &candidate_id).await?;
                        if before != after {
                            return Err(source_changed().into());
                        }
                        revalidate_marketing_purchase(
                            connection, &holding, &company, &catalogue, &witness, now,
                        )
                        .await?;
                        Ok(receipt)
                    })
                },
            )
            .await
    }

    pub async fn link_campaign_cost<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: CommandKey,
        campaign_id: String,
        journal_line_id: String,
        evidence: String,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::write_access(),
                MarketingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let campaign_id = campaign_id.clone();
                    let journal_line_id = journal_line_id.clone();
                    let evidence = evidence.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        if !configuration.allows(current.holding_id(), &company) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let actor = marketing_actor(current)?;
                        if !actor
                            .permissions
                            .iter()
                            .any(|value| value == "finance.read")
                        {
                            return Err(finance_permission_required().into());
                        }
                        let now = clock.now();
                        let catalogue = current_package_catalogue()?;
                        let authority: Value =
                            serde_json::from_str(&actor.authority_json())
                                .unwrap_or(serde_json::Value::Object(Default::default()));
                        let link = CampaignCostLink {
                            company_id: &actor.company_id,
                            reviewer_id: &actor.user_id,
                            campaign_id: &campaign_id,
                            journal_line_id: &journal_line_id,
                            evidence: &evidence,
                            command_key: key.as_str(),
                        };
                        let request_hash =
                            campaign_cost_link_command(&link, now.get(), authority.clone())
                                .request_hash;
                        let record_id = format!("campaign-cost-{}", key.as_str());
                        let stored_hash: Option<String> = sqlx::query_scalar(
                            "SELECT receipt.request_hash FROM command_receipts receipt \
                             WHERE receipt.command_id=$1 AND receipt.operation=$2 \
                             AND receipt.record_id=$3 AND receipt.actor_id=$4 \
                             AND receipt.authority_json::jsonb->>'companyId'=$5",
                        )
                        .bind(key.as_str())
                        .bind(LINK_COST_OPERATION)
                        .bind(&record_id)
                        .bind(&actor.user_id)
                        .bind(&actor.company_id)
                        .fetch_optional(&mut *connection)
                        .await?;
                        if stored_hash.is_some()
                            && stored_hash.as_deref() != Some(request_hash.as_str())
                        {
                            return Err(BusinessError::new(
                                FailureKind::Conflict,
                                "IDEMPOTENCY_CONFLICT",
                                "This command key belongs to a different request.",
                            )
                            .into());
                        }
                        let replayed = stored_hash.is_some();
                        let purpose = if replayed {
                            CapabilityPurpose::History
                        } else {
                            CapabilityPurpose::SettleExisting
                        };
                        let witness = marketing_purchase_witness(
                            connection, &holding, &company, &catalogue, purpose, now,
                        )
                        .await?;
                        let finance_witness = {
                            let mut purchases = PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                connection,
                                &catalogue,
                            );
                            let inspection = purchases
                                .inspect(
                                    &PurchaseRequest {
                                        capabilities: vec!["finance.accounting".into()],
                                        purpose: CapabilityPurpose::History,
                                        mode: PackageEnforcementMode::Enforced,
                                    },
                                    now,
                                )
                                .await
                                .map_err(business)?;
                            let witness = inspection.witness.clone();
                            inspection.require_allowed()?;
                            witness
                        };
                        let before =
                            campaign_source_witness(connection, &actor, &campaign_id).await?;
                        let result = link_campaign_cost_on_connection(
                            &actor,
                            &link,
                            &PgMarketingFinanceLinkGuard,
                            &PgMarketingCostLinkCommitPort::new(),
                            connection,
                            now,
                            authority,
                        )
                        .await?;
                        let after =
                            campaign_source_witness(connection, &actor, &campaign_id).await?;
                        if before != after {
                            return Err(source_changed().into());
                        }
                        revalidate_marketing_purchase(
                            connection, &holding, &company, &catalogue, &witness, now,
                        )
                        .await?;
                        revalidate_marketing_purchase(
                            connection,
                            &holding,
                            &company,
                            &catalogue,
                            &finance_witness,
                            now,
                        )
                        .await?;
                        Ok(result)
                    })
                },
            )
            .await
    }

    /// Create one native Marketing campaign. The current Account session,
    /// selected Company workspace, current IAM, same-unit new-work purchase
    /// admission, Company campaign witness, owner command and receipt stay in
    /// one serializable Holding transaction.
    pub async fn create_campaign<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: CommandKey,
        campaign: MarketingCampaignCreateInput,
    ) -> Result<MarketingCommandReceipt, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::write_access(),
                MarketingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let campaign = campaign.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        if !configuration.allows(current.holding_id(), &company) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let actor = marketing_actor(current)?;
                        let now = clock.now();
                        let catalogue = current_package_catalogue()?;
                        let record_id = format!("campaign-{}", key.as_str());
                        let replayed = command_replayed(
                            connection,
                            &key,
                            &actor,
                            "marketing.campaign.create",
                            &record_id,
                        )
                        .await?;
                        let purpose = if replayed {
                            CapabilityPurpose::History
                        } else {
                            CapabilityPurpose::NewWork
                        };
                        let witness = marketing_purchase_witness(
                            connection, &holding, &company, &catalogue, purpose, now,
                        )
                        .await?;
                        let before = campaign_set_witness(connection, &actor, &record_id).await?;
                        let receipt = create_marketing_campaign(
                            &actor,
                            &campaign,
                            key.as_str(),
                            &mut PgMarketingLead,
                            connection,
                            now,
                        )
                        .await
                        .map_err(business)?;
                        let after = campaign_set_witness(connection, &actor, &record_id).await?;
                        if before != after {
                            return Err(source_changed().into());
                        }
                        revalidate_marketing_purchase(
                            connection, &holding, &company, &catalogue, &witness, now,
                        )
                        .await?;
                        Ok(receipt)
                    })
                },
            )
            .await
    }

    /// Create one native Marketing lead candidate from an approved form. The
    /// form configuration witness, same-unit new-work purchase admission,
    /// owner command, engagement and receipt stay in one serializable Holding
    /// transaction.
    pub async fn create_candidate<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: CommandKey,
        candidate: MarketingLeadCandidateInput,
    ) -> Result<MarketingCommandReceipt, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::write_access(),
                MarketingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let candidate = candidate.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        if !configuration.allows(current.holding_id(), &company) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let actor = marketing_actor(current)?;
                        let now = clock.now();
                        let catalogue = current_package_catalogue()?;
                        let record_id = format!("marketing-candidate-{}", key.as_str());
                        let replayed = command_replayed(
                            connection,
                            &key,
                            &actor,
                            "marketing.candidate.create",
                            &record_id,
                        )
                        .await?;
                        let purpose = if replayed {
                            CapabilityPurpose::History
                        } else {
                            CapabilityPurpose::NewWork
                        };
                        let witness = marketing_purchase_witness(
                            connection, &holding, &company, &catalogue, purpose, now,
                        )
                        .await?;
                        let before = candidate_form_witness(
                            connection,
                            &actor,
                            &candidate.form_id,
                            candidate.form_version,
                        )
                        .await?;
                        let receipt = create_marketing_candidate(
                            &actor,
                            &candidate,
                            key.as_str(),
                            &mut PgMarketingLead,
                            connection,
                            now,
                        )
                        .await
                        .map_err(business)?;
                        let after = candidate_form_witness(
                            connection,
                            &actor,
                            &candidate.form_id,
                            candidate.form_version,
                        )
                        .await?;
                        if before != after {
                            return Err(source_changed().into());
                        }
                        revalidate_marketing_purchase(
                            connection, &holding, &company, &catalogue, &witness, now,
                        )
                        .await?;
                        Ok(receipt)
                    })
                },
            )
            .await
    }

    /// Draft one native Marketing asset. The Company asset witness, same-unit
    /// new-work purchase admission and owner command stay in one serializable
    /// Holding transaction.
    pub async fn create_asset<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: CommandKey,
        asset: MarketingAssetCreateInput,
    ) -> Result<MarketingCommandReceipt, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::write_access(),
                MarketingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let asset = asset.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        if !configuration.allows(current.holding_id(), &company) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let actor = marketing_actor(current)?;
                        let now = clock.now();
                        let catalogue = current_package_catalogue()?;
                        let record_id = format!("marketing-{}-{}", asset.kind, key.as_str());
                        let replayed = command_replayed(
                            connection,
                            &key,
                            &actor,
                            "marketing.asset.create",
                            &record_id,
                        )
                        .await?;
                        let purpose = if replayed {
                            CapabilityPurpose::History
                        } else {
                            CapabilityPurpose::NewWork
                        };
                        let witness = marketing_purchase_witness(
                            connection, &holding, &company, &catalogue, purpose, now,
                        )
                        .await?;
                        let before = asset_set_witness(connection, &actor, &record_id).await?;
                        let receipt = create_marketing_asset(
                            &actor,
                            &asset,
                            key.as_str(),
                            &mut PgMarketingLead,
                            connection,
                            now,
                        )
                        .await
                        .map_err(business)?;
                        let after = asset_set_witness(connection, &actor, &record_id).await?;
                        if before != after {
                            return Err(source_changed().into());
                        }
                        revalidate_marketing_purchase(
                            connection, &holding, &company, &catalogue, &witness, now,
                        )
                        .await?;
                        Ok(receipt)
                    })
                },
            )
            .await
    }

    /// Review one native Marketing asset. Activation is new work; reject and
    /// retire settle the existing reviewed asset. Replays use history
    /// admission. The immutable asset source witness, purchase admission and
    /// owner transition stay in one serializable Holding transaction.
    pub async fn review_asset<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        asset_id: String,
        key: CommandKey,
        review: MarketingAssetReviewInput,
    ) -> Result<MarketingCommandReceipt, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.command_input(input),
                Self::write_access(),
                MarketingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let asset_id = asset_id.clone();
                    let key = key.clone();
                    let review = review.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        if !configuration.allows(current.holding_id(), &company) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.write")?;
                        let actor = marketing_actor(current)?;
                        let now = clock.now();
                        let catalogue = current_package_catalogue()?;
                        let operation = match review.action.as_str() {
                            "activate" => "marketing.asset.activate",
                            "reject" => "marketing.asset.reject",
                            "retire" => "marketing.asset.retire",
                            _ => return Err(command_body_invalid().into()),
                        };
                        let replayed =
                            command_replayed(connection, &key, &actor, operation, &asset_id)
                                .await?;
                        let purpose = if replayed {
                            CapabilityPurpose::History
                        } else if review.action == "activate" {
                            CapabilityPurpose::NewWork
                        } else {
                            CapabilityPurpose::SettleExisting
                        };
                        let witness = marketing_purchase_witness(
                            connection, &holding, &company, &catalogue, purpose, now,
                        )
                        .await?;
                        let before = asset_source_witness(connection, &actor, &asset_id).await?;
                        let receipt = review_marketing_asset(
                            &actor,
                            &asset_id,
                            &review,
                            key.as_str(),
                            &mut PgMarketingLead,
                            connection,
                            now,
                        )
                        .await
                        .map_err(business)?;
                        let after = asset_source_witness(connection, &actor, &asset_id).await?;
                        if before != after {
                            return Err(source_changed().into());
                        }
                        revalidate_marketing_purchase(
                            connection, &holding, &company, &catalogue, &witness, now,
                        )
                        .await?;
                        Ok(receipt)
                    })
                },
            )
            .await
    }

    pub async fn read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<MarketingCampaignHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let configuration = self.configuration.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                MarketingSources,
                move |_connection, current| {
                    let configuration = configuration.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        if !configuration.allows(current.holding_id(), &company) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        // No trusted Commerce mode or same-unit purchase
                        // witness has been bound to this composition yet.
                        Err(unavailable().into())
                    })
                },
            )
            .await
    }

    /// Authenticated bare `GET /marketing` workspace read: the current
    /// Account session, selected Holding/Company and `records.read`
    /// role are enforced by the authorizer unit, then the owner
    /// workspace (assets, candidate list, branches, campaign
    /// summary/ledger, cost sources, per-form readiness) runs on the
    /// same connection behind the approved workspace ports, with the
    /// purchase witness revalidated before commit. This is the
    /// workspace branch of `marketing_route_http_router`; the `id=`
    /// branch stays on `lead_read`.
    pub async fn workspace_read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
    ) -> Result<MarketingWorkspaceHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                MarketingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        if !configuration.allows(current.holding_id(), &company) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let mode = purchase_mode()?;
                        let actor = marketing_actor(current)?;
                        let witness = Arc::new(std::sync::Mutex::new(None));
                        let finance_witness = Arc::new(std::sync::Mutex::new(None));
                        let finance = Arc::new(MarketingWorkspaceFinancePort {
                            holding: holding.clone(),
                            company: company.clone(),
                            now,
                            witness: witness.clone(),
                            finance_witness: finance_witness.clone(),
                        });
                        let ports = NativeR3WorkspacePorts {
                            campaign_summary_enforced: mode != PackageEnforcementMode::Disabled,
                            cost_sources: Some(finance.clone()),
                            form_readiness: None,
                            publications: Some(finance.clone()),
                            purchase_envelope: Some(finance),
                        };
                        let data = read_marketing_workspace(
                            &actor,
                            &mut PgMarketingLead,
                            &ports,
                            connection,
                            now,
                        )
                        .await
                        .map_err(business)?;
                        let witness =
                            take_witness(&witness).map_err(PgTransactionError::Business)?;
                        let finance_witness = take_witness(&finance_witness)
                            .map_err(PgTransactionError::Business)?;
                        if mode != PackageEnforcementMode::Disabled && witness.is_none() {
                            return Err(unavailable().into());
                        }
                        if let Some(witness) = witness {
                            let catalogue = current_package_catalogue()?;
                            PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                connection,
                                &catalogue,
                            )
                            .revalidate(&witness, now)
                            .await
                            .map_err(business)?
                            .require_allowed()?;
                        }
                        if let Some(witness) = finance_witness {
                            let catalogue = current_package_catalogue()?;
                            PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                connection,
                                &catalogue,
                            )
                            .revalidate(&witness, now)
                            .await
                            .map_err(business)?
                            .require_allowed()?;
                        }
                        Ok(MarketingWorkspaceHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }

    pub async fn lead_read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        candidate: Option<String>,
    ) -> Result<MarketingLeadHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                MarketingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let candidate = candidate.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        if !configuration.allows(current.holding_id(), &company) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let mode = purchase_mode()?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        let actor = MarketingLeadActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: workspace.company_id.as_str().to_owned(),
                            branch_id: workspace.branch_id.clone(),
                            department_id: workspace.department_id.clone(),
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: Some(assignment.role.clone()),
                            authority_revision: Some(selected.revision()),
                            assignment_version: Some(assignment.version),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                        };
                        let mut repository = PgMarketingLead;
                        let mut witness = None;
                        let data = match candidate.as_deref() {
                            Some(id) => {
                                if mode == PackageEnforcementMode::Disabled {
                                    let detail =
                                        lead_detail(&actor, id, &mut repository, connection, now)
                                            .await
                                            .map_err(business)?;
                                    serde_json::json!({
                                        "candidate": detail.candidate,
                                        "history": detail.history,
                                    })
                                } else {
                                    candidate_source_witness(connection, &actor, id)
                                        .await
                                        .map_err(business)?;
                                    let flags = capability_flags(
                                        connection,
                                        &holding,
                                        &company,
                                        "sales.marketing",
                                        mode,
                                        now,
                                    )
                                    .await?;
                                    if !flags.history {
                                        return Err(package_required().into());
                                    }
                                    witness = Some(flags.witness.clone());
                                    let detail =
                                        lead_detail(&actor, id, &mut repository, connection, now)
                                            .await
                                            .map_err(business)?;
                                    let crm = capability_flags(
                                        connection,
                                        &holding,
                                        &company,
                                        "sales.crm",
                                        mode,
                                        now,
                                    )
                                    .await?;
                                    let has = |permission: &str| {
                                        actor.permissions.iter().any(|value| value == permission)
                                    };
                                    let sales = has("commerce.read")
                                        && has("commerce.sales")
                                        && handoff_assignment_allowed(
                                            connection,
                                            &actor,
                                            "commerce.read",
                                        )
                                        .await
                                        .map_err(business)?
                                        && handoff_assignment_allowed(
                                            connection,
                                            &actor,
                                            "commerce.sales",
                                        )
                                        .await
                                        .map_err(business)?;
                                    let can_write = has("records.write");
                                    let can_handoff = can_write
                                        && sales
                                        && detail.candidate.created_by != actor.user_id;
                                    serde_json::json!({
                                        "candidate": detail.candidate,
                                        "history": detail.history,
                                        "purchase": {
                                            "newWork": flags.new_work,
                                            "settleExisting": flags.settle,
                                            "history": flags.history,
                                            "revision": flags.revision,
                                        },
                                        "canWrite": can_write,
                                        "canHandoff": can_handoff,
                                        "handoffPurchase": {
                                            "newWork": crm.new_work && flags.new_work,
                                            "settleExisting": crm.settle && flags.settle,
                                            "history": crm.history && flags.history,
                                            "revision": crm.revision,
                                        },
                                    })
                                }
                            }
                            None => {
                                if mode != PackageEnforcementMode::Disabled {
                                    let flags = capability_flags(
                                        connection,
                                        &holding,
                                        &company,
                                        "sales.marketing",
                                        mode,
                                        now,
                                    )
                                    .await?;
                                    if !flags.history {
                                        return Err(package_required().into());
                                    }
                                    witness = Some(flags.witness);
                                }
                                let assets =
                                    asset_profiles(&actor, &mut repository, connection, now)
                                        .await
                                        .map_err(business)?;
                                serde_json::to_value(assets).map_err(|_| unavailable())?
                            }
                        };
                        if let Some(witness) = witness {
                            let catalogue = current_package_catalogue()?;
                            PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                connection,
                                &catalogue,
                            )
                            .revalidate(&witness, now)
                            .await
                            .map_err(business)?
                            .require_allowed()?;
                        }
                        Ok(MarketingLeadHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

impl<C> MarketingService<C>
where
    C: Clock + Send + Sync + 'static,
{
    pub async fn engagement_timeline_read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        query: EngagementTimelineQuery,
    ) -> Result<EngagementTimelineHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let configuration = self.configuration.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                MarketingSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let configuration = configuration.clone();
                    let clock = clock.clone();
                    let query = query.clone();
                    Box::pin(async move {
                        let company = current.selection().workspace().company_id.clone();
                        if !configuration.allows(current.holding_id(), &company) {
                            return Err(scope().into());
                        }
                        current.require_permission("records.read")?;
                        let now = clock.now();
                        let mode = purchase_mode()?;
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        let actor = MarketingLeadActor {
                            user_id: current.user_id().as_str().to_owned(),
                            company_id: workspace.company_id.as_str().to_owned(),
                            branch_id: workspace.branch_id.clone(),
                            department_id: workspace.department_id.clone(),
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: Some(assignment.role.clone()),
                            authority_revision: Some(selected.revision()),
                            assignment_version: Some(assignment.version),
                            permissions: current.command_iam_metadata().permissions.clone(),
                            modules: current.modules().to_vec(),
                            expires_at: current.expires_at(),
                        };
                        let mut witness = None;
                        let data = if mode == PackageEnforcementMode::Disabled {
                            let page = read_engagement_timeline(
                                &actor,
                                &query,
                                &mut PgMarketingLead,
                                connection,
                                now,
                            )
                            .await
                            .map_err(business)?;
                            serde_json::to_value(page).map_err(|_| unavailable())?
                        } else {
                            candidate_source_witness(connection, &actor, &query.candidate_id)
                                .await
                                .map_err(business)?;
                            let flags = capability_flags(
                                connection,
                                &holding,
                                &company,
                                "sales.marketing",
                                mode,
                                now,
                            )
                            .await?;
                            if !flags.history {
                                return Err(package_required().into());
                            }
                            witness = Some(flags.witness.clone());
                            let page = read_engagement_timeline(
                                &actor,
                                &query,
                                &mut PgMarketingLead,
                                connection,
                                now,
                            )
                            .await
                            .map_err(business)?;
                            let mut data =
                                serde_json::to_value(page).map_err(|_| unavailable())?;
                            if let Some(object) = data.as_object_mut() {
                                object.insert(
                                    "purchase".into(),
                                    serde_json::json!({
                                        "newWork": flags.new_work,
                                        "settleExisting": flags.settle,
                                        "history": flags.history,
                                        "revision": flags.revision,
                                    }),
                                );
                                object.insert(
                                    "canWrite".into(),
                                    serde_json::json!(
                                        actor
                                            .permissions
                                            .iter()
                                            .any(|value| value == "records.write")
                                    ),
                                );
                            }
                            data
                        };
                        if let Some(witness) = witness {
                            let catalogue = current_package_catalogue()?;
                            PgCompanyPurchaseReader::new(
                                holding.clone(),
                                company.clone(),
                                connection,
                                &catalogue,
                            )
                            .revalidate(&witness, now)
                            .await
                            .map_err(business)?
                            .require_allowed()?;
                        }
                        Ok(EngagementTimelineHttpResponse {
                            data,
                            context: context(current),
                        })
                    })
                },
            )
            .await
    }
}

pub struct MarketingBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<MarketingService<C>>,
}

impl<C: Clock + Send + Sync + 'static> MarketingBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<MarketingService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            self.service
                .configuration
                .resolve_read(headers, branch, department)?,
        ))
    }

    fn command_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            self.service
                .configuration
                .resolve_command(headers, branch, department)?,
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> MarketingCampaignHttpBackend for MarketingBackend<C> {
    fn read<'a>(
        &'a self,
        request: MarketingCampaignHttpReadRequest<'a>,
    ) -> MarketingCampaignHttpFuture<'a, MarketingCampaignHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .read(request.host, proof, move || Ok(selection))
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> MarketingLeadHttpBackend for MarketingBackend<C> {
    fn read<'a>(
        &'a self,
        request: MarketingLeadHttpReadRequest<'a>,
    ) -> MarketingLeadHttpFuture<'a, MarketingLeadHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .lead_read(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.candidate_id.map(str::to_owned),
                )
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> MarketingWorkspaceHttpBackend for MarketingBackend<C> {
    fn read<'a>(
        &'a self,
        request: MarketingWorkspaceHttpRequest<'a>,
    ) -> MarketingWorkspaceHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .workspace_read(request.host, proof, move || Ok(selection))
                .await
                .map_err(business)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> EngagementTimelineHttpBackend for MarketingBackend<C> {
    fn timeline<'a>(
        &'a self,
        request: EngagementTimelineHttpRequest<'a>,
    ) -> EngagementTimelineHttpFuture<'a, EngagementTimelineHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .engagement_timeline_read(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.query.clone(),
                )
                .await
                .map_err(business)
        })
    }

    fn record_engagement<'a>(
        &'a self,
        request: RecordEngagementHttpRequest<'a>,
    ) -> RecordEngagementHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let receipt = self
                .service
                .record_engagement(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.candidate_id,
                    request.key,
                    request.command.action_input(),
                )
                .await
                .map_err(business)?;
            let data = serde_json::to_value(receipt).map_err(|_| unavailable())?;
            Ok(RecordEngagementHttpResponse { data })
        })
    }
}

impl<C: Clock + Send + Sync + 'static> MarketingLeadCommandHttpBackend for MarketingBackend<C> {
    fn record_engagement<'a>(
        &'a self,
        request: MarketingLeadCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: MarketingLeadActionInput = serde_json::from_value(request.body.clone())
                .map_err(|_| crate::marketing::command_request_invalid())?;
            if input.action != "record-engagement" {
                return Err(BusinessError::invalid(
                    "MARKETING_COMMAND_NOT_NATIVE",
                    "Only the native Marketing engagement command is available.",
                ));
            }
            let receipt = self
                .service
                .record_engagement(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.candidate_id.to_owned(),
                    request.key.clone(),
                    input,
                )
                .await
                .map_err(business)?;
            receipt_reply(receipt)
        })
    }

    fn handoff_candidate<'a>(
        &'a self,
        request: MarketingLeadCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: MarketingLeadActionInput = serde_json::from_value(request.body.clone())
                .map_err(|_| command_body_invalid())?;
            if input.action != "handoff" {
                return Err(BusinessError::invalid(
                    "MARKETING_COMMAND_NOT_NATIVE",
                    "Only the native Marketing handoff command is available.",
                ));
            }
            let receipt = self
                .service
                .handoff_candidate(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.candidate_id.to_owned(),
                    request.key.clone(),
                    input,
                )
                .await
                .map_err(business)?;
            receipt_reply(receipt)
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
            let (proof, selection) = self.command_context(request.headers)?;
            let body: LinkCostBody = serde_json::from_value(request.body.clone())
                .map_err(|_| command_body_invalid())?;
            let result = self
                .service
                .link_campaign_cost(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.key.clone(),
                    body.campaign_id,
                    body.journal_line_id,
                    body.evidence,
                )
                .await
                .map_err(business)?;
            link_cost_envelope(result)
        })
    }

    fn create_campaign<'a>(
        &'a self,
        request: MarketingCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let campaign: MarketingCampaignCreateInput =
                serde_json::from_value(request.body.clone()).map_err(|_| command_body_invalid())?;
            let receipt = self
                .service
                .create_campaign(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.key.clone(),
                    campaign,
                )
                .await
                .map_err(business)?;
            receipt_reply(receipt)
        })
    }

    fn create_candidate<'a>(
        &'a self,
        request: MarketingCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let candidate: MarketingLeadCandidateInput =
                serde_json::from_value(request.body.clone()).map_err(|_| command_body_invalid())?;
            let receipt = self
                .service
                .create_candidate(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.key.clone(),
                    candidate,
                )
                .await
                .map_err(business)?;
            receipt_reply(receipt)
        })
    }

    fn create_asset<'a>(
        &'a self,
        request: MarketingCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let asset: MarketingAssetCreateInput =
                serde_json::from_value(request.body.clone()).map_err(|_| command_body_invalid())?;
            let receipt = self
                .service
                .create_asset(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.key.clone(),
                    asset,
                )
                .await
                .map_err(business)?;
            receipt_reply(receipt)
        })
    }

    fn review_asset<'a>(
        &'a self,
        request: MarketingAssetReviewHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let review: MarketingAssetReviewInput =
                serde_json::from_value(request.body.clone()).map_err(|_| command_body_invalid())?;
            let receipt = self
                .service
                .review_asset(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.asset_id.to_owned(),
                    request.key.clone(),
                    review,
                )
                .await
                .map_err(business)?;
            receipt_reply(receipt)
        })
    }
}

fn receipt_reply(receipt: MarketingCommandReceipt) -> Result<serde_json::Value, BusinessError> {
    let value = serde_json::to_value(receipt).map_err(|_| unavailable())?;
    Ok(serde_json::json!({ "data": value }))
}

fn command_body_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_COMMAND_REQUEST_INVALID",
        "Use one bounded Marketing command.",
    )
}

fn command_request_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_COMMAND_REQUEST_INVALID",
        "Use one bounded Marketing engagement command.",
    )
}

#[allow(dead_code)]
fn _router(
    targets: Vec<
        erpx_marketing_server::public::campaign_attribution_http::MarketingCampaignHttpTarget,
    >,
) -> Result<axum::Router, BusinessError> {
    erpx_marketing_server::public::campaign_attribution_http::marketing_campaign_http_router(
        targets,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(permissions: &[&str]) -> MarketingLeadActor {
        MarketingLeadActor {
            user_id: "user".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            assignment_id: "assignment".into(),
            role: Some("role".into()),
            authority_revision: Some(1),
            assignment_version: Some(1),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            modules: vec!["marketing".into()],
            expires_at: 0,
        }
    }

    fn poisoned() -> Arc<std::sync::Mutex<Option<PurchaseWitness>>> {
        let slot = Arc::new(std::sync::Mutex::new(None));
        let held = slot.clone();
        let thread = std::thread::spawn(move || {
            let _guard = held.lock().unwrap();
            panic!("poison");
        });
        assert!(thread.join().is_err());
        slot
    }

    #[test]
    fn poisoned_witness_fails_closed() {
        let slot = poisoned();
        assert!(take_witness(&slot).is_err());
    }

    #[test]
    fn sealed_finance_read_comes_from_actor_permissions() {
        assert!(sealed_permission(&actor(&["finance.read"]), "finance.read"));
        assert!(!sealed_permission(&actor(&["records.write"]), "finance.read"));
        assert!(!sealed_permission(&actor(&[]), "finance.read"));
    }

    #[test]
    fn candidate_witness_matches_owner_scoped_predicates() {
        assert!(CANDIDATE_SOURCE_WITNESS_SQL.contains("($3::text IS NULL OR candidate.branch_id=$3)"));
        assert!(CANDIDATE_SOURCE_WITNESS_SQL.contains("($4::text IS NULL OR candidate.department_id=$4)"));
        assert!(!CANDIDATE_SOURCE_WITNESS_SQL.contains("candidate.branch_id IS NULL"));
        assert!(!CANDIDATE_SOURCE_WITNESS_SQL.contains("candidate.department_id IS NULL"));
    }

    #[test]
    fn renumbered_binds_in_order() {
        assert_eq!(renumbered("a=? AND b=?"), "a=$1 AND b=$2");
        assert_eq!(renumbered("none"), "none");
    }

    use erpx_platform_runtime_server::public::http_support::{HeaderName, HeaderValue};

    fn config_company(value: &str) -> CompanyId {
        CompanyId::new(value).unwrap()
    }

    fn many(count: usize) -> BTreeSet<CompanyId> {
        (0..count)
            .map(|i| config_company(&format!("local-co-{i}")))
            .collect()
    }

    fn selected_headers(company: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", company),
            ("x-erpx-context-revision", "1"),
            ("x-erpx-context-assignment", "grant-1"),
            ("x-erpx-context-assignment-version", "1"),
        ] {
            headers.insert(
                name.parse::<HeaderName>().unwrap(),
                value.parse::<HeaderValue>().unwrap(),
            );
        }
        headers
    }

    #[test]
    fn allows_selected_company_in_same_holding_only() {
        let holding = HoldingId::new("h001").unwrap();
        let other = HoldingId::new("h002").unwrap();
        let configuration = MarketingConfiguration::with_companies(holding.clone(), many(257));
        assert!(configuration.allows(&holding, &config_company("local-co-0")));
        assert!(configuration.allows(&holding, &config_company("local-co-256")));
        assert!(!configuration.allows(&holding, &config_company("local-co-257")));
        assert!(!configuration.allows(&other, &config_company("local-co-0")));
        assert_eq!(configuration.holding().as_str(), "h001");
        assert_eq!(configuration.companies().len(), 257);
        assert_eq!(configuration.company(), None);
        let empty = MarketingConfiguration::with_companies(holding.clone(), BTreeSet::new());
        assert!(!empty.allows(&holding, &config_company("local-co-0")));
        assert_eq!(empty.company(), None);
        let sole = MarketingConfiguration::new(holding.clone(), config_company("local-co-0"));
        assert_eq!(sole.company().map(CompanyId::as_str), Some("local-co-0"));
        assert_eq!(sole.companies().len(), 1);
    }

    #[test]
    fn resolve_read_uses_selected_actor_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = MarketingConfiguration::with_companies(holding, many(257));
        let headers = selected_headers("local-co-256");
        let request = configuration.resolve_read(&headers, None, None).unwrap();
        assert_eq!(request.company_id.as_str(), "local-co-256");
        assert!(request.expected.is_some());
        assert!(!request.mutation);
    }

    #[test]
    fn resolve_read_rejects_nonmember_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = MarketingConfiguration::with_companies(holding, many(257));
        let headers = selected_headers("local-co-999");
        let error = configuration.resolve_read(&headers, None, None).unwrap_err();
        assert_eq!(error.code, "MARKETING_SCOPE_REQUIRED");
    }

    #[test]
    fn resolve_read_without_selection_fails_closed_on_multiple_companies() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = MarketingConfiguration::with_companies(holding, many(2));
        let error = configuration
            .resolve_read(&HeaderMap::new(), None, None)
            .unwrap_err();
        assert_eq!(error.code, "MARKETING_SCOPE_REQUIRED");
    }

    #[test]
    fn resolve_read_without_selection_uses_sole_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = MarketingConfiguration::new(holding, config_company("local-co-0"));
        let request = configuration
            .resolve_read(&HeaderMap::new(), None, None)
            .unwrap();
        assert_eq!(request.company_id.as_str(), "local-co-0");
        assert!(request.expected.is_none());
        assert!(!request.mutation);
    }

    #[test]
    fn resolve_read_rejects_partial_selection() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = MarketingConfiguration::new(holding, config_company("local-co-0"));
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-erpx-context-company".parse::<HeaderName>().unwrap(),
            "local-co-0".parse::<HeaderValue>().unwrap(),
        );
        let error = configuration.resolve_read(&headers, None, None).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn resolve_command_uses_selected_member_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = MarketingConfiguration::with_companies(holding, many(257));
        let headers = selected_headers("local-co-256");
        let request = configuration.resolve_command(&headers, None, None).unwrap();
        assert_eq!(request.company_id.as_str(), "local-co-256");
        assert!(request.expected.is_some());
        assert!(request.mutation);
    }

    #[test]
    fn resolve_command_rejects_nonmember_company() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = MarketingConfiguration::with_companies(holding, many(257));
        let headers = selected_headers("local-co-999");
        let error = configuration
            .resolve_command(&headers, None, None)
            .unwrap_err();
        assert_eq!(error.code, "MARKETING_SCOPE_REQUIRED");
    }

    #[test]
    fn resolve_command_rejects_missing_selection() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = MarketingConfiguration::with_companies(holding, many(2));
        let error = configuration
            .resolve_command(&HeaderMap::new(), None, None)
            .unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }

    #[test]
    fn resolve_command_rejects_duplicate_selection_header() {
        let holding = HoldingId::new("h001").unwrap();
        let configuration = MarketingConfiguration::with_companies(holding, many(2));
        let mut headers = selected_headers("local-co-1");
        headers.append(
            "x-erpx-context-revision".parse::<HeaderName>().unwrap(),
            "2".parse::<HeaderValue>().unwrap(),
        );
        let error = configuration.resolve_command(&headers, None, None).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    }
}
