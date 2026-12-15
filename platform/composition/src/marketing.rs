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
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_marketing_server::public::campaign_attribution::{
    MarketingCampaignEntitlement, MarketingCampaignEntitlementPort, MarketingCampaignFuture,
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
    create_candidate as create_marketing_candidate, lead_detail,
    record_engagement as record_marketing_engagement, review_asset as review_marketing_asset,
};
use erpx_marketing_server::public::lead_candidate_command_http::{
    MarketingAssetReviewHttpRequest, MarketingCommandHttpRequest, MarketingLeadCommandHttpBackend,
    MarketingLeadCommandHttpFuture, MarketingLeadCommandHttpRequest,
};
use erpx_crm_server::public::leads_native::LeadActor;
use erpx_marketing_server::public::lead_candidate::{
    CrmLeadHandoffPort, handoff_candidate as handoff_marketing_candidate,
};
use erpx_marketing_server::public::link_cost::{CampaignCostLink, campaign_cost_link_command};
use erpx_marketing_server::public::native_commit_postgres::execute_commit_on_connection;
use erpx_marketing_server::public::lead_candidate_http::{
    MarketingLeadHttpBackend, MarketingLeadHttpFuture, MarketingLeadHttpReadRequest,
    MarketingLeadHttpResponse,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    TimestampMillis,
};
use serde_json::Value;
use sqlx::PgConnection;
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


use erpx_files_server::public::attachment_dispatcher::{
    AttachmentDispatchActor, authorize_attachment_target,
};
use erpx_files_server::public::quality_hold_policy::QualityHoldOperation;
use erpx_marketing_server::public::marketing_route_http::{
    MarketingWorkspaceHttpBackend, MarketingWorkspaceHttpFuture, MarketingWorkspaceHttpRequest,
    MarketingWorkspaceHttpResponse,
};
use erpx_marketing_server::public::marketing_workspace::{
    MarketingPurchaseEnvelope, MarketingWorkspacePorts, workspace,
};
use erpx_marketing_server::public::native_command::statement as marketing_statement;
use erpx_marketing_server::public::native_lane_40::{
    Lane40ReadInput, PgLane40Reader, RD_CAMPAIGN_SUMMARY, RD_FORM_CONTENT_ROW,
    read as lane40_read,
};
use erpx_marketing_server::public::native_read::RD_BRANCHES;
use erpx_marketing_server::public::public_presentation::{
    MEDIA_SQL, ContentRow, MediaRow, presentation_value,
};
use erpx_marketing_server::public::public_submission::refs as marketing_refs;
use erpx_marketing_server::public::{ReadScope, bind as bind_marketing_read};
use erpx_work_projection_server::public::work_navigation_http::canonical_destination_links;
use sqlx::Row;


/// `?` -> `$n` renumbering for owner read-plan statements executed on a
/// `PgConnection` (byte-copy of `ecommerce_route.rs:91-104`).
fn renumbered(plan_sql: &str) -> String {
    let mut out = String::with_capacity(plan_sql.len() + 8);
    let mut index = 0usize;
    for ch in plan_sql.chars() {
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

/// Execute one owner statement (already `$n`-bound) on this connection and
/// keep every row as JSON via `to_jsonb(source)` (the `order_section`
/// precedent, `ecommerce_route.rs:109-127`). Binds are text-or-NULL,
/// matching `BoundPlan.binds` (`adapters/native_read.rs:49`) and the
/// lane-40 `fetch_text` pattern (`native_lane_40/postgres.rs:147-150`).
async fn json_rows(
    c: &mut PgConnection,
    sql: &str,
    binds: Vec<Option<String>>,
) -> Result<Vec<Value>, BusinessError> {
    let wrapped = format!("SELECT to_jsonb(source) FROM ({sql}) source");
    let mut query = sqlx::query(sqlx::AssertSqlSafe(wrapped.as_str()));
    for bind in binds {
        query = query.bind(bind);
    }
    let rows = query.fetch_all(&mut *c).await.map_err(|_| unavailable())?;
    let mut values = Vec::with_capacity(rows.len());
    for row in &rows {
        values.push(row.try_get::<Value, _>(0).map_err(|_| unavailable())?);
    }
    Ok(values)
}


struct MarketingWorkspacePortsImpl {
    holding: HoldingId,
    company: CompanyId,
    mode: PackageEnforcementMode,
    clock: Arc<dyn Clock + Send + Sync>, // supplies `now` (trait has no now param)
    pool: DatabasePool,                   // PgLane40Reader::new(pool.clone()) per summary/content read
    witness: std::sync::Mutex<Option<PurchaseWitness>>, // filled by purchase_envelope
    dispatch_actor: AttachmentDispatchActor,
}

fn workspace_dispatch_actor(current: &AuthorizedWorkContext) -> AttachmentDispatchActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let scope = match assignment.scope_kind {
        WorkScopeKind::Holding => "holding",
        WorkScopeKind::Branch => "branch",
        WorkScopeKind::Department => "department",
    };
    AttachmentDispatchActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        email: String::new(),
        branch_id: workspace.branch_id.as_ref().map(|id| id.as_str().to_owned()),
        department_id: workspace.department_id.as_ref().map(|id| id.as_str().to_owned()),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        holding_id: current.holding_id().as_str().to_owned(),
        assignment_scope: scope.to_owned(),
        scope_kind: scope.to_owned(),
        person_user_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
    }
}

impl MarketingWorkspacePortsImpl {
    /// One validated lane-40 read on its own pool unit (TS split:
    /// `readMarketingLane40*` ran over separate HTTP/PDA reads,
    /// `adapters/marketing.ts:60-85`). `lane40_read` rechecks company
    /// scope and the kind invariant before returning rows
    /// (`native_lane_40/application.rs:25-51`).
    async fn lane40_rows(
        &self,
        company_id: &str,
        input: Lane40ReadInput,
    ) -> Result<Vec<Value>, BusinessError> {
        let reader = PgLane40Reader::new(self.pool.clone());
        let result = lane40_read(&reader, &input, company_id).await?;
        Ok(result.rows)
    }
}


impl MarketingWorkspacePorts for MarketingWorkspacePortsImpl {
    fn branches<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        Box::pin(async move {
            // Plan binds [company, branch, branch]
            // (`public/native_read.rs:1161-1169`); SQL `PLAN_BRANCHES`
            // (`:331-335`). TS oracle: `adapters/marketing.ts:65`.
            let plan = bind_marketing_read(
                RD_BRANCHES,
                &ReadScope {
                    company_id: Some(&actor.company_id),
                    branch_id: actor.branch_id.as_ref().map(|id| id.as_str()),
                    ..Default::default()
                },
            )?;
            let sql = renumbered(plan.sql);
            json_rows(c, &sql, plan.binds).await.map_err(PgTransactionError::Business)
        })
    }

    fn campaign_summary<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        Box::pin(async move {
            // Lane-40 pool read; `c` unused by design (TS split above).
            // `enforced` is strict `=== 'enforced'` (`marketing.ts:69`);
            // it selects the provenance guard in `campaign_summary_sql`
            // (`native_lane_40/postgres.rs:75-87`).
            self.lane40_rows(
                &actor.company_id,
                Lane40ReadInput {
                    kind: RD_CAMPAIGN_SUMMARY.to_owned(),
                    branch_id: actor.branch_id.as_ref().map(|id| id.as_str().to_owned()),
                    department_id: actor.department_id.as_ref().map(|id| id.as_str().to_owned()),
                    record_id: None,
                    asset_id: None,
                    version: None,
                    enforced: self.mode == PackageEnforcementMode::Enforced,
                    limit: None,
                },
            )
            .await.map_err(PgTransactionError::Business)
        })
    }

    fn campaigns<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        Box::pin(async move {
            // Owner statement, already `$1`-bound — do not renumber:
            // `SELECT id,code,name,version FROM marketing_campaigns
            // WHERE company_id=$1 ORDER BY code`
            // (`adapters/native_command_sql.rs:44-49`).
            // TS oracle: `adapters/campaigns.ts:26`.
            let statement = marketing_statement("marketing_campaigns_read")
                .ok_or_else(unavailable)?;
            json_rows(c, statement.sql, vec![Some(actor.company_id.clone())]).await.map_err(PgTransactionError::Business)
        })
    }

    fn cost_sources<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        Box::pin(async move {
            // Finance-history gate first (TS `marketingCostSources`
            // returns `[]` unless `marketingFinanceHistory`,
            // `adapters/campaigns.ts:40`; semantics `adapters/purchases.ts:42`:
            // disabled ⇒ true, no `finance.read` ⇒ false, else
            // `finance.accounting` history). The assembler only calls
            // this when `canLinkCost` holds (`finance.read` +
            // `records.write`, `marketing_workspace.rs:290-294`), so the
            // permission arm is belt-and-braces parity, not dead logic
            // the implementer may delete.
            let enabled = self.mode == PackageEnforcementMode::Disabled
                || (actor.permissions.iter().any(|p| p == "finance.read")
                    && capability_flags(
                        c,
                        &self.holding,
                        &self.company,
                        "finance.accounting",
                        self.mode,
                        self.clock.now(),
                    )
                    .await?
                    .history);
            if !enabled {
                return Ok(vec![]);
            }
            // Kind literal: the const is not publicly re-exported (§1).
            // SQL (bind `[company]`, LIMIT 200):
            // `native_finance_read_sql.rs:9671-9677`. Field set =
            // TS `MarketingExpenseSource` (finance `marketing-expenses.ts`).
            let statement = erpx_finance_server::public::native_finance_read::read_statement(
                "finance_rd_marketing_expense_sources",
            )
            .ok_or_else(unavailable)?;
            let sql = renumbered(statement.sql);
            json_rows(c, &sql, vec![Some(actor.company_id.clone())]).await.map_err(PgTransactionError::Business)
        })
    }

    fn form_readiness<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
        configuration_json: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError> {
        Box::pin(async move {
            // Parse refs first; error propagates
            // (`MARKETING_PRESENTATION_INVALID`, `native_public_submission/domain.rs:221-225`).
            // TS oracle: `marketingPresentationReferences` (`adapters/public-form.ts:17`).
            let refs = marketing_refs(configuration_json)?;
            // Content: lane-40 exact-row pool read (TS `content()` parity,
            // `adapters/public-form.ts:24-28`). `enforced` is unused by
            // this kind (`native_lane_40/postgres.rs:237-253`) — pass
            // `false` exactly as the TS caller omits it. Branch/department
            // are not inputs to the form-content SQL (`:101-109`).
            // `ContentRow` has no `Deserialize` (`native_public_presentation/domain.rs:19-24`),
            // so construct it field-wise; `lane40_read`'s `check_form_row`
            // (`application.rs:40-44`) already guarantees the three fields.
            let content = match &refs.content {
                Some((asset_id, version)) => {
                    let rows = self
                        .lane40_rows(
                            &actor.company_id,
                            Lane40ReadInput {
                                kind: RD_FORM_CONTENT_ROW.to_owned(),
                                branch_id: None,
                                department_id: None,
                                record_id: None,
                                asset_id: Some(asset_id.clone()),
                                version: Some(*version),
                                enforced: false,
                                limit: None,
                            },
                        )
                        .await?;
                    match rows.first() {
                        Some(row) => Some(ContentRow {
                            id: row
                                .get("id")
                                .and_then(Value::as_str)
                                .ok_or_else(unavailable)?
                                .to_owned(),
                            version: row
                                .get("version")
                                .and_then(Value::as_i64)
                                .ok_or_else(unavailable)?,
                            preview_json: row
                                .get("preview_json")
                                .and_then(Value::as_str)
                                .ok_or_else(unavailable)?
                                .to_owned(),
                        }),
                        None => None,
                    }
                }
                None => None,
            };
            // Media: owner `MEDIA_SQL` on `c` (binds
            // `[publication, publication, company, asset]`, asset =
            // `refs.content.0`; `refs()` guarantees content exists when
            // media is present, `domain.rs:264-266`). Typed-row mapping
            // mirrors the owner `PgUnit::media`
            // (`native_public_presentation/postgres.rs:100-125`).
            // TS oracle: `approvedMarketingCreative`
            // (`adapters/public-form.ts:29`).
            let media = match (&refs.media, &refs.content) {
                (Some(publication_id), Some((asset_id, _))) => {
                    let row = sqlx::query(MEDIA_SQL)
                        .bind(publication_id)
                        .bind(publication_id)
                        .bind(&actor.company_id)
                        .bind(asset_id)
                        .fetch_optional(&mut *c)
                        .await
                        .map_err(|_| unavailable())?;
                    row.map(|row| {
                        Ok::<_, BusinessError>(MediaRow {
                            id: row.try_get("id").map_err(|_| unavailable())?,
                            alt_text: row.try_get("alt_text").map_err(|_| unavailable())?,
                            revision: row.try_get("revision").map_err(|_| unavailable())?,
                            derivative_media_type: row
                                .try_get("derivative_media_type")
                                .map_err(|_| unavailable())?,
                        })
                    })
                    .transpose()?
                }
                _ => None,
            };
            // Returns `{ready, blockers, content|media|null}` object
            // (`native_public_presentation/domain.rs:117-141`); the
            // assembler rejects non-objects with
            // `MARKETING_SOURCE_INVALID` (`marketing_workspace.rs:213-226`).
            presentation_value(&refs, content.as_ref(), media.as_ref()).map_err(PgTransactionError::Business)
        })
    }

    fn publications<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
        asset_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        Box::pin(async move {
            // TS `listAttachmentPublications(write, a, 'marketing_asset', id)`
            // (`adapters/marketing.ts:89`), impl
            // `application/attachments/service.ts:772-774`, in exact order:
            // (0) registry purpose — `publicationTargetPolicy` finds the
            //     first `publication: true` policy for the target type
            //     (`service.ts:769-771`); for `marketing_asset` that is
            //     `creative` (`domain/attachments/remaining-operational-policy.ts:87-90`,
            //     pinned by composition test `media_publication_manage.rs:434`).
            //     No policy ⇒ `422 PUBLICATION_TARGET_UNSUPPORTED` (same
            //     literal as `media_publication_manage.rs:64-69`).
            // (1) read policy on `c` via the Files dispatcher — runs
            //     `currentAttachmentActor` assembly, then the
            //     marketing-asset branch (records.read + marketing module
            //     precheck, registered asset-fact read, creative⇒content,
            //     branch/department scope; `domain/remaining_operational_policy.rs:848-879`).
            //     Any error propagates (whole workspace fails, TS parity).
            //     Post-scope marketing purchase witness (history purpose
            //     for read, `attachment-purchases.ts:29,38`) is checked
            //     explicitly next, in TS order (dispatcher scope first,
            //     then purchase — `adapters/attachments/policy.ts:123`).
            // (2) publish probe ⇒ `can_manage`: read-only posture skips
            //     the probe (`service.ts:773` `!attachmentsV2ReadOnly()`);
            //     a Forbidden (403) publish denial downgrades to `false`
            //     (incl. the new-work purchase check below, which is a
            //     403 in TS); every other error propagates. Mapping
            //     mirrors `media_publication_manage::map_result`
            //     (`:117-128`).
            // (3) rows on `c` from the Files wave-1b registry (already
            //     `$n`-bound, binds `[company_id, "marketing_asset", asset_id]`,
            //     `files_wave1b.rs:626,628`). The assembler keeps only
            //     `state == "approved"` (`approved_items`,
            //     `marketing_workspace.rs:229-234,308`), so manage-vs-approved
            //     differs only in rows fetched, never in output.
            let purpose = crate::media_publication_manage::publication_purpose("marketing_asset")
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "PUBLICATION_TARGET_UNSUPPORTED",
                        "This target does not publish media.",
                    )
                })?;
            let dispatcher = crate::attachment_dispatcher_ports::StaffAttachmentDispatcherPorts::new();
            let catalogue: Vec<&str> = crate::media_publication_manage::permission_ids()
                .iter()
                .map(String::as_str)
                .collect();
            let now = self.clock.now().get();
            authorize_attachment_target(
                c,
                &dispatcher,
                &self.dispatch_actor,
                "marketing_asset",
                purpose,
                asset_id,
                QualityHoldOperation::Read,
                now,
                &catalogue,
                &self.dispatch_actor.modules,
            )
            .await
            .map_err(business)?;
            if self.mode != PackageEnforcementMode::Disabled
                && !capability_flags(
                    c,
                    &self.holding,
                    &self.company,
                    "sales.marketing",
                    self.mode,
                    self.clock.now(),
                )
                .await?
                .history
            {
                return Err(package_required().into());
            }
            let can_manage = if erpx_files_server::public::attachment_features::attachments_v2_read_only() {
                false
            } else {
                match authorize_attachment_target(
                    c,
                    &dispatcher,
                    &self.dispatch_actor,
                    "marketing_asset",
                    purpose,
                    asset_id,
                    QualityHoldOperation::Publish,
                    now,
                    &catalogue,
                    &self.dispatch_actor.modules,
                )
                .await
                {
                    Ok(_) => {
                        // Publish purchase purpose for an asset target is
                        // `new-work` (`attachment-purchases.ts:29`); its
                        // 403 downgrades to `false` exactly like a
                        // dispatcher Forbidden above.
                        self.mode == PackageEnforcementMode::Disabled
                            || capability_flags(
                                c,
                                &self.holding,
                                &self.company,
                                "sales.marketing",
                                self.mode,
                                self.clock.now(),
                            )
                            .await?
                            .new_work
                    }
                    Err(PgTransactionError::Business(error))
                        if error.kind == FailureKind::Forbidden =>
                    {
                        false
                    }
                    Err(PgTransactionError::Business(error)) => return Err(PgTransactionError::Business(error)),
                    Err(PgTransactionError::Persistence(_)) => return Err(unavailable().into()),
                }
            };
            let kind = if can_manage {
                "RD_FILES_PUBLICATION_LIST_MANAGE"
            } else {
                "RD_FILES_PUBLICATION_LIST_APPROVED"
            };
            let sql = erpx_files_server::public::files_wave1b::sql(kind).ok_or_else(unavailable)?;
            json_rows(
                c,
                sql,
                vec![
                    Some(actor.company_id.clone()),
                    Some("marketing_asset".to_owned()),
                    Some(asset_id.to_owned()),
                ],
            )
            .await.map_err(PgTransactionError::Business)
        })
    }

    fn purchase_envelope<'a>(
        &'a self,
        actor: &'a MarketingLeadActor,
        c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, Option<MarketingPurchaseEnvelope>, BusinessError> {
        Box::pin(async move {
            // Disabled ⇒ no envelope fields (TS `marketingSourceAccess`
            // returns `undefined`, `adapters/purchases.ts:40`).
            if self.mode == PackageEnforcementMode::Disabled {
                return Ok(None);
            }
            let now = self.clock.now();
            let flags = capability_flags(
                c,
                &self.holding,
                &self.company,
                "sales.marketing",
                self.mode,
                now,
            )
            .await?;
            // TS `requireMarketingPurchasedRead` 403
            // (`adapters/purchases.ts:41`); same helper/code as
            // `lead_read` (`marketing.rs:463-469,1416-1418`).
            if !flags.history {
                return Err(package_required().into());
            }
            *self.witness.lock().map_err(|_| unavailable())? = Some(flags.witness.clone());
            // `costHistory` = TS `marketingFinanceHistory`
            // (`adapters/purchases.ts:42`): disabled ⇒ true (unreachable
            // in this branch), no `finance.read` ⇒ false (short-circuit:
            // do not inspect), else `finance.accounting` history.
            // The finance witness is deliberately NOT stored — only the
            // `sales.marketing` witness is revalidated in §6, mirroring
            // `lead_read` (`:1419,1428-1440`).
            let cost_history = actor.permissions.iter().any(|p| p == "finance.read")
                && capability_flags(
                    c,
                    &self.holding,
                    &self.company,
                    "finance.accounting",
                    self.mode,
                    now,
                )
                .await?
                .history;
            // Merge oracle: `adapters/marketing.ts:104` +
            // controls shape `adapters/purchases.ts:40`.
            Ok(Some(MarketingPurchaseEnvelope {
                purchase: serde_json::json!({
                    "newWork": flags.new_work,
                    "settleExisting": flags.settle,
                    "history": flags.history,
                    "revision": flags.revision,
                }),
                can_write: actor.permissions.iter().any(|p| p == "records.write"),
                cost_history: serde_json::json!(cost_history),
            })).map_err(PgTransactionError::Business)
        })
    }

    fn publications_readable(&self) -> bool {
        // TS gate `attachmentsV2Readable()` (`adapters/marketing.ts:92`
        // ports wiring); process-env adapter wrapper, no closure (§1).
        erpx_files_server::public::attachment_features::attachments_v2_readable()
    }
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

struct MarketingEntitlementImpl;

impl MarketingCampaignEntitlementPort for MarketingEntitlementImpl {
    type Error = BusinessError;

    fn entitlement<'a>(
        &'a mut self,
        _company_id: &'a str,
    ) -> MarketingCampaignFuture<'a, MarketingCampaignEntitlement, Self::Error> {
        // The selected composition has not yet bound trusted Commercial
        // enforcement and purchase facts. Do not treat their absence as the
        // disabled mode: that could expose data while enforcement is active.
        Box::pin(async { Err(unavailable()) })
    }
}

#[derive(Clone)]
pub struct MarketingConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl MarketingConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

pub(crate) fn marketing_actor(current: &AuthorizedWorkContext) -> Result<MarketingLeadActor, BusinessError> {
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
                            connection,
                            &holding,
                            &company,
                            &catalogue,
                            purpose,
                            now,
                        )
                        .await?;
                        let receipt = submit_on_connection(connection, &application, now_ms)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        revalidate_marketing_purchase(
                            connection,
                            &holding,
                            &company,
                            &catalogue,
                            &witness,
                            now,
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
                            connection,
                            &holding,
                            &company,
                            &catalogue,
                            &witness,
                            now,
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

async fn candidate_source_witness(
    connection: &mut PgConnection,
    actor: &MarketingLeadActor,
    candidate_id: &str,
) -> Result<String, Error> {
    let branch = actor.branch_id.as_ref().map(|value| value.as_str());
    let department = actor.department_id.as_ref().map(|value| value.as_str());
    sqlx::query_scalar(
        "SELECT (to_jsonb(candidate) - 'status' - 'crm_lead_id' - 'reviewed_by' - 'version' - 'updated_at')::text \
         FROM marketing_lead_candidates candidate \
         WHERE candidate.id=$1 AND candidate.company_id=$2 \
         AND ($3::text IS NULL OR candidate.branch_id IS NULL OR candidate.branch_id=$3) \
         AND ($4::text IS NULL OR candidate.department_id IS NULL OR candidate.department_id=$4)",
    )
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
    pool: DatabasePool,
}

impl<C: Clock + Send + Sync + 'static> MarketingService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: MarketingConfiguration,
        clock: Arc<C>,
        pool: DatabasePool,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            pool,
        }
    }

    pub fn company(&self) -> &CompanyId {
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
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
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
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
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
        let company = self.configuration.company.clone();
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
                    let company = company.clone();
                    let clock = clock.clone();
                    let candidate_id = candidate_id.clone();
                    let key = key.clone();
                    let action = action.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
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

    /// Link one campaign cost to a finance journal line. The session
    /// finance authority (`finance.read` + `records.write`), same-unit
    /// settle-existing purchase admission, the owner statement-commit and
    /// its receipt ledger stay in one serializable Holding transaction.
    pub async fn link_campaign_cost<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        key: CommandKey,
        campaign_id: String,
        journal_line_id: String,
        evidence: String,
    ) -> Result<serde_json::Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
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
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let campaign_id = campaign_id.clone();
                    let journal_line_id = journal_line_id.clone();
                    let evidence = evidence.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("finance.read")?;
                        current.require_permission("records.write")?;
                        let actor = marketing_actor(current)?;
                        let now = clock.now();
                        let catalogue = current_package_catalogue()?;
                        let record_id = format!("campaign-cost-{}", key.as_str());
                        let replayed = command_replayed(
                            connection,
                            &key,
                            &actor,
                            "marketing.campaign.link-cost",
                            &record_id,
                        )
                        .await?;
                        let purpose = if replayed {
                            CapabilityPurpose::History
                        } else {
                            CapabilityPurpose::SettleExisting
                        };
                        let witness = marketing_purchase_witness(
                            connection, &holding, &company, &catalogue, purpose, now,
                        )
                        .await?;
                        let command = campaign_cost_link_command(
                            &CampaignCostLink {
                                company_id: &actor.company_id,
                                reviewer_id: &actor.user_id,
                                campaign_id: &campaign_id,
                                journal_line_id: &journal_line_id,
                                evidence: &evidence,
                                command_key: key.as_str(),
                            },
                            now.get(),
                            context(current),
                        );
                        if replayed {
                            let prior = sqlx::query_scalar::<_, String>(
                                "SELECT request_hash FROM command_receipts receipt \
                                 WHERE receipt.command_id=$1 AND receipt.operation=$2 \
                                 AND receipt.record_id=$3 AND receipt.actor_id=$4 \
                                 AND receipt.authority_json::jsonb->>'companyId'=$5",
                            )
                            .bind(key.as_str())
                            .bind("marketing.campaign.link-cost")
                            .bind(&record_id)
                            .bind(&actor.user_id)
                            .bind(&actor.company_id)
                            .fetch_optional(&mut *connection)
                            .await?;
                            if prior.as_deref() != Some(command.request_hash.as_str()) {
                                return Err(BusinessError::new(
                                    FailureKind::Conflict,
                                    "IDEMPOTENCY_CONFLICT",
                                    "This command key belongs to a different request.",
                                )
                                .into());
                            }
                        } else {
                            execute_commit_on_connection(
                                connection,
                                key.as_str(),
                                &actor.user_id,
                                &actor.assignment_id,
                                &actor.company_id,
                                now.get(),
                                &command,
                            )
                            .await
                            .map_err(PgTransactionError::Business)?;
                        }
                        revalidate_marketing_purchase(
                            connection, &holding, &company, &catalogue, &witness, now,
                        )
                        .await?;
                        Ok(command.result)
                    })
                },
            )
            .await
    }

    /// Hand one reviewed Marketing candidate to CRM. The current Account
    /// session, selected Company workspace, current IAM, same-unit
    /// settle-existing purchase admission, the owner candidate transaction
    /// (CRM lead create on this connection), engagement and receipt stay
    /// in one serializable Holding transaction.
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
        let company = self.configuration.company.clone();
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
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let candidate_id = candidate_id.clone();
                    let action = action.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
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
                        let witness = marketing_purchase_witness(
                            connection, &holding, &company, &catalogue, purpose, now,
                        )
                        .await?;
                        let before =
                            candidate_source_witness(connection, &actor, &candidate_id).await?;
                        let mut crm = CrmLeadHandoffPort {
                            actor: LeadActor {
                                user_id: actor.user_id.clone(),
                                company_id: actor.company_id.clone(),
                                can_read: current.has_permission("commerce.read"),
                                can_sales: current.has_permission("commerce.sales"),
                                can_manage: current.has_permission("commerce.approve"),
                                can_pms: current.has_permission("pms.read"),
                                can_support: current.has_permission("support.read"),
                                same_person_ids: Vec::new(),
                            },
                            department_id: actor
                                .department_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                        };
                        let receipt = handoff_marketing_candidate(
                            &actor,
                            &candidate_id,
                            &action,
                            key.as_str(),
                            &mut PgMarketingLead,
                            &mut crm,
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
        let company = self.configuration.company.clone();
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
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let campaign = campaign.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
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
        let company = self.configuration.company.clone();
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
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let candidate = candidate.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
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
        let company = self.configuration.company.clone();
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
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let asset = asset.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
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
        let company = self.configuration.company.clone();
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
                    let company = company.clone();
                    let clock = clock.clone();
                    let asset_id = asset_id.clone();
                    let key = key.clone();
                    let review = review.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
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
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                MarketingSources,
                move |_connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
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
        let company = self.configuration.company.clone();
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
                    let company = company.clone();
                    let clock = clock.clone();
                    let candidate = candidate.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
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
                                    let detail = lead_detail(
                                        &actor,
                                        id,
                                        &mut repository,
                                        connection,
                                        now,
                                    )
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
                                    let detail = lead_detail(
                                        &actor,
                                        id,
                                        &mut repository,
                                        connection,
                                        now,
                                    )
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
                                        actor
                                            .permissions
                                            .iter()
                                            .any(|value| value == permission)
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
    let company = self.configuration.company.clone();
    let clock = self.clock.clone();
    let pool = self.pool.clone();
    self.authorizer
        .execute_with_sources_deferred(
            host,
            proof,
            self.input(input),
            Self::access(),
            MarketingSources,
            move |connection, current| {
                let holding = holding.clone();
                let company = company.clone();
                let clock = clock.clone();
                let pool = pool.clone();
                Box::pin(async move {
                    if current.holding_id() != &holding
                        || current.selection().workspace().company_id != company
                    {
                        return Err(scope().into());
                    }
                    current.require_permission("records.read")?;
                    let now = clock.now();
                    let mode = purchase_mode()?;
                    let actor = marketing_actor(current)?;
                    let clock_dyn: Arc<dyn Clock + Send + Sync> = clock.clone();
                    let ports = MarketingWorkspacePortsImpl {
                        holding: holding.clone(),
                        company: company.clone(),
                        mode,
                        clock: clock_dyn,
                        pool,
                        witness: std::sync::Mutex::new(None),
                        dispatch_actor: workspace_dispatch_actor(current),
                    };
                    let mut repository = PgMarketingLead;
                    // `workspace()` returns `PgTransactionError` already
                    // (`marketing_workspace.rs:280`) = this closure's
                    // `Error` — propagate directly, no `map_err(business)`.
                    let mut data =
                        workspace(&actor, &mut repository, &ports, connection, now).await?;
                    // Lane-2 read half (r106 §3.A.2): rewrite destination
                    // hrefs before returning, on the read reply only.
                    canonical_destination_links(&mut data);
                    // Witness revalidation, mirroring `lead_read:1428-1440`.
                    // `ports` is closure-owned, so read the cell directly.
                    let witness =
                        ports.witness.lock().map_err(|_| unavailable())?.clone();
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
                    Ok(MarketingWorkspaceHttpResponse {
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
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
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
        let field = |name: &'static str| -> Result<&str, BusinessError> {
            let mut values = headers.get_all(name).iter();
            let first = values.next();
            if values.next().is_some() {
                return Err(BusinessError::invalid(
                    "MARKETING_CONTEXT_REQUIRED",
                    "Use one current work context.",
                ));
            }
            first
                .and_then(|value| value.to_str().ok())
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "MARKETING_CONTEXT_REQUIRED",
                        "Use the current work revision and assignment.",
                    )
                })
        };
        let revision = field("x-erpx-context-revision")?
            .parse::<i64>()
            .map_err(|_| {
                BusinessError::invalid(
                    "MARKETING_CONTEXT_REQUIRED",
                    "Use the current work revision.",
                )
            })?;
        if revision < 0 {
            return Err(BusinessError::invalid(
                "MARKETING_CONTEXT_REQUIRED",
                "Use the current work revision.",
            ));
        }
        let assignment_id = AssignmentId::new(field("x-erpx-context-assignment")?)?;
        let assignment_version = field("x-erpx-context-assignment-version")?
            .parse::<i64>()
            .map_err(|_| {
                BusinessError::invalid(
                    "MARKETING_CONTEXT_REQUIRED",
                    "Use the current assignment version.",
                )
            })?;
        if assignment_version < 1 {
            return Err(BusinessError::invalid(
                "MARKETING_CONTEXT_REQUIRED",
                "Use the current assignment version.",
            ));
        }
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: Some(ExpectedWorkSelection {
                    revision,
                    assignment_id,
                    assignment_version,
                }),
                mutation: true,
            },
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
            // Read context (`mutation: false, expected: None`,
            // `context()` at `:1471-1490`) — correct for GET; do not
            // use `command_context`.
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .workspace_read(request.host, proof, move || Ok(selection))
                .await
                .map_err(business)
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

    fn link_campaign_cost<'a>(
        &'a self,
        request: MarketingCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let campaign_id = request
                .body
                .get("campaignId")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(command_body_invalid)?
                .to_owned();
            let journal_line_id = request
                .body
                .get("journalLineId")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(command_body_invalid)?
                .to_owned();
            let evidence = request
                .body
                .get("evidence")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(command_body_invalid)?
                .to_owned();
            let result = self
                .service
                .link_campaign_cost(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.key.clone(),
                    campaign_id,
                    journal_line_id,
                    evidence,
                )
                .await
                .map_err(business)?;
            Ok(serde_json::json!({ "data": result }))
        })
    }

    fn handoff_candidate<'a>(
        &'a self,
        request: MarketingLeadCommandHttpRequest<'a>,
    ) -> MarketingLeadCommandHttpFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.command_context(request.headers)?;
            let input: MarketingLeadActionInput = serde_json::from_value(request.body.clone())
                .map_err(|_| crate::marketing::command_request_invalid())?;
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
