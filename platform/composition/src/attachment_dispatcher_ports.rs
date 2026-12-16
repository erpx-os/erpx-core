//! Staff `AttachmentDispatcherPorts` aggregate for native media
//! publications (OC326 B1), plus the `PublicationActor`-keyed
//! dispatch-actor enrichment the publish probe needs (OC168 B2).
//!
//! Shape mirrors the landed precedents rather than inventing new
//! ones: `StaffGenericBindPorts` (`generic_attachment_bind.rs`)
//! delegates to `PortalDispatcherPorts` with real current-assignment
//! and portal-binding reads and fail-closed stubs everywhere else,
//! and `DispatcherPublicationManagePort<E, P>`
//! (`media_publication_manage.rs`) is generic over this aggregate
//! and the enrichment. Like those siblings the aggregate holds no
//! pool: every port runs on the caller's `&mut PgConnection`, so one
//! stateless instance serves any Holding pool (the per-Holding pool
//! binding stays in `DispatcherPublicationManagePort::new`).
//!
//! Real bindings here: current assignment (identity
//! `pc_current_assignment_policy` read, via the adapter below),
//! portal binding (`PgPortalBindingFacts`, `Enforced` per
//! `cust360_bind.rs`), the legal-item facts (`StaffLegalItemFacts`:
//! retained `legalAccess` order over the Legal registered plans),
//! and the seven publish-blocking family facts
//! ports (brand, product, POS product-image, marketing campaign,
//! marketing asset, ecommerce listing, PMS), each executing its owner's registered
//! read on the caller's connection (see the port impls below).
//! Every other family is fail-closed (`UnavailableFacts`): reached,
//! it refuses instead of fabricating facts — the remaining named
//! gap `GAP-STAFF-DISPATCHER-FAMILY-PORTS` for non-publishable
//! families. Swap the delegated type per family as those ports
//! land; never fabricate a scope.
//!
//! Enrichment is a real identity read keyed by `PublicationActor`
//! (the OC168 B2 identity-read path): role, scope kind/node and the
//! published-role permission set come from the current assignment
//! row, branch/department IDs from the Organization workspace
//! resolution of the bridge slugs, and `person_user_ids` from the
//! Identity member/person aliases, all on the caller's connection
//! inside the probe transaction. A missing or workspace-inapplicable
//! assignment refuses with the retained 404; every decode or source
//! failure refuses unavailable — never an empty grant. `email`
//! stays empty for staff actors (generic-bind precedent).
//! `media_r3::mount_publications` mounts this aggregate (OC326 gate
//! flipped after B-lite); the remaining stubbed families above are
//! non-publishable and unreachable from the publish probe.

#[cfg(feature = "existing-business")]
use crate::media_publication_manage::PublicationDispatchActorPort;
#[cfg(feature = "existing-business")]
use crate::staff_task_files_owner_bind::StaffTaskFilesOwnerBind;
#[cfg(feature = "existing-business")]
use crate::support_ticket_files_bind::SupportTicketFilesBind;
#[cfg(feature = "existing-business")]
use erpx_brand_server::public::native_lane_40::{BRANCH_GUARD_SQL, COMPANY_GUARD_SQL};
#[cfg(feature = "existing-business")]
use erpx_commerce_server::public::native_commerce_read_sql::read_statement as commerce_read;
#[cfg(feature = "existing-business")]
use erpx_commerce_server::public::native_commerce_read_sql::RD_POLICY_PRODUCT;
#[cfg(feature = "existing-business")]
use erpx_ecommerce_server::public::ecommerce_read_tail_r3::{RD_LISTING, plan as ecommerce_plan};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::attachment_dispatcher::{
    AttachmentDispatchActor, AttachmentDispatcherPorts,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::brand_policy::BrandFactsPort;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::legal_item_policy::{
    LegalItemFacts as FilesLegalItemFacts, LegalItemFactsPort, LegalItemQuery,
};
#[cfg(feature = "existing-business")]
use erpx_legal_server::public::legal_read_plan::{
    LEGAL_RD_MEMBER_EDIT_POINT, LEGAL_RD_SETTINGS_ENABLED, plan_legal_read,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::current_attachment_actor::{
    AttachmentActorView, CurrentAssignmentFacts, CurrentAssignmentFactsPort,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::finance_operations_policy::{
    FinanceOperationsOwnerFacts, FinanceOperationsOwnerQuery, PmsOwnerFactsPort,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::marketing_campaign_policy::{
    MarketingCampaignFacts, MarketingCampaignFactsPort,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::native_media_publications::PublicationActor;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::portal_attachment_commands::{
    PgCurrentAssignmentFacts, PgPortalBindingFacts, PortalDispatcherPorts, PortalPurchaseMode,
    UnavailableFacts,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::pos_product_image_policy::{
    PosProductImageFacts, PosProductImageFactsPort, PosProductImageQuery,
};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::product_policy::{ProductFacts, ProductFactsPort};
#[cfg(feature = "existing-business")]
use erpx_files_server::public::quality_hold_policy::{QualityHoldFacts, QualityHoldFactsPort};
#[cfg(feature = "existing-business")]
use erpx_quality_server::public::attachment_descriptor::read_quality_attachment_descriptor;
#[cfg(feature = "existing-business")]
use erpx_files_server::public::remaining_operational_policy::{
    EcommerceListingFactsPort, MarketingAssetFacts, MarketingAssetFactsPort,
    OperationalTargetFacts,
};
#[cfg(feature = "existing-business")]
use erpx_identity_access_server::public::effective_authority::effective_authority_permissions;
#[cfg(feature = "existing-business")]
use erpx_identity_access_server::public::work_context::{
    WorkAssignmentFact, WorkScopeKind, WorkspaceLineageFact, assignment_applies,
};
#[cfg(feature = "existing-business")]
use erpx_marketing_server::public::native_read::{
    RD_ATTACHMENT_FACT_ASSET, RD_ATTACHMENT_FACT_CAMPAIGN, plan as marketing_plan,
};
#[cfg(feature = "existing-business")]
use erpx_organization_server::public::{
    PgOrganizationReader, WorkspaceRouteQuery, lock_hierarchy_sources, read_company_context,
    resolve_workspace,
};
#[cfg(feature = "existing-business")]
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
#[cfg(feature = "existing-business")]
use erpx_pos_server::public::attachment_policy_reads::{
    ATTACHMENT_POLICY_PRODUCT, sql as pos_read_sql,
};
#[cfg(feature = "existing-business")]
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
#[cfg(feature = "existing-business")]
use sqlx::{PgConnection, Row};

/// Staff current-assignment adapter: the per-port adapter over the
/// landed identity read (`PgCurrentAssignmentFacts`, the Files
/// mirror of identity's registered `pc_current_assignment_policy`
/// with retained bind order assignment/company/user/role/now/now/
/// branch/department). Delegation is 1:1 on the caller's
/// connection; JSON decode failures stay backend unavailability in
/// the inner read, never an empty grant.
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffCurrentAssignmentFacts {
    inner: PgCurrentAssignmentFacts,
}

#[cfg(feature = "existing-business")]
impl CurrentAssignmentFactsPort for StaffCurrentAssignmentFacts {
    fn read_current_assignment<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentActorView,
        now: i64,
    ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError> {
        Box::pin(async move { self.inner.read_current_assignment(c, actor, now).await })
    }
}

/// Mirror retained `?` positional placeholders to Postgres `$n`
/// (composition precedent in `work_probe`/`procurement`). Owner
/// statements carry bound values only; no literal `?` occurs.
#[cfg(feature = "existing-business")]
fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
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

#[cfg(feature = "existing-business")]
fn facts_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STAFF_ATTACHMENT_FACTS_UNAVAILABLE",
        "This attachment fact source is unavailable.",
    )
}

#[cfg(feature = "existing-business")]
fn brand_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BRAND_MANAGEMENT_READ_UNAVAILABLE",
        "The native Brand management read is unavailable.",
    )
}

/// Staff Brand facts: the registered Brand guard statements
/// (`BRANCH_GUARD_SQL` binds `[target_id, company_id]`,
/// `COMPANY_GUARD_SQL` binds `[target_id]`) on the caller's
/// connection. Row presence is data, not a grant.
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffBrandFacts;

#[cfg(feature = "existing-business")]
impl BrandFactsPort for StaffBrandFacts {
    fn read_active_branch<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            let row = sqlx::query(BRANCH_GUARD_SQL)
                .bind(target_id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(brand_unavailable()))?;
            Ok(row.is_some())
        })
    }

    fn read_active_company<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            let row = sqlx::query(COMPANY_GUARD_SQL)
                .bind(target_id)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(brand_unavailable()))?;
            Ok(row.is_some())
        })
    }
}

/// Staff product facts: the registered Commerce product read
/// (`RD_POLICY_PRODUCT`, binds `[target_id, company_id]`).
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffProductFacts;

#[cfg(feature = "existing-business")]
impl ProductFactsPort for StaffProductFacts {
    fn read_product<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<ProductFacts>, BusinessError> {
        Box::pin(async move {
            let statement = commerce_read(RD_POLICY_PRODUCT).ok_or_else(|| {
                PgTransactionError::Business(facts_unavailable())
            })?;
            let sql = renumber(statement.sql);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(target_id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(facts_unavailable()))?;
            row.map(|row| {
                Ok::<ProductFacts, BusinessError>(ProductFacts {
                    company_id: row
                        .try_get("company_id")
                        .map_err(|_| facts_unavailable())?,
                    version: row.try_get("version").map_err(|_| facts_unavailable())?,
                })
            })
            .transpose()
            .map_err(PgTransactionError::from)
        })
    }
}

/// Staff POS product facts: the registered POS statement
/// (`ATTACHMENT_POLICY_PRODUCT`, binds the 12 retired-order values
/// `[target_id, company_id, department_id, assignment_id, user_id,
/// role, now, now, permission, branch_id, branch_id, branch_id]`).
/// Row presence is data, not a grant: the statement's
/// assignment/register witness must hold or no row returns.
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffPosProductFacts;

#[cfg(feature = "existing-business")]
impl PosProductImageFactsPort for StaffPosProductFacts {
    fn read_pos_product<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a PosProductImageQuery,
    ) -> PgWorkFuture<'a, Option<PosProductImageFacts>, BusinessError> {
        Box::pin(async move {
            let statement = pos_read_sql(ATTACHMENT_POLICY_PRODUCT).ok_or_else(|| {
                PgTransactionError::Business(facts_unavailable())
            })?;
            let sql = renumber(statement);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(&query.target_id)
                .bind(&query.company_id)
                .bind(query.department_id.clone())
                .bind(&query.assignment_id)
                .bind(&query.user_id)
                .bind(&query.role)
                .bind(query.now)
                .bind(query.now)
                .bind(query.permission)
                .bind(query.branch_id.clone())
                .bind(query.branch_id.clone())
                .bind(query.branch_id.clone())
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(facts_unavailable()))?;
            row.map(|row| {
                Ok::<PosProductImageFacts, BusinessError>(PosProductImageFacts {
                    company_id: row
                        .try_get("company_id")
                        .map_err(|_| facts_unavailable())?,
                    version: row.try_get("version").map_err(|_| facts_unavailable())?,
                })
            })
            .transpose()
            .map_err(PgTransactionError::from)
        })
    }
}

/// Staff marketing-campaign facts: the registered Marketing read
/// (`RD_ATTACHMENT_FACT_CAMPAIGN`, binds `[target_id, company_id]`).
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffMarketingCampaignFacts;

#[cfg(feature = "existing-business")]
impl MarketingCampaignFactsPort for StaffMarketingCampaignFacts {
    fn read_marketing_campaign<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<MarketingCampaignFacts>, BusinessError> {
        Box::pin(async move {
            let plan = marketing_plan(RD_ATTACHMENT_FACT_CAMPAIGN).ok_or_else(|| {
                PgTransactionError::Business(facts_unavailable())
            })?;
            let sql = renumber(plan.sql);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(target_id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(facts_unavailable()))?;
            row.map(|row| {
                Ok::<MarketingCampaignFacts, BusinessError>(MarketingCampaignFacts {
                    company_id: row
                        .try_get("company_id")
                        .map_err(|_| facts_unavailable())?,
                    version: row.try_get("version").map_err(|_| facts_unavailable())?,
                })
            })
            .transpose()
            .map_err(PgTransactionError::from)
        })
    }
}

/// Staff ecommerce-listing facts: the registered Ecommerce listing
/// read (`RD_LISTING`, binds `[listing_id, company_id]`; the same
/// listing-join-channel row as the TS `ecommerceListingChannelRow`
/// fact, whose branch/department projections are SQL `NULL`).
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffRemainingEcommerceFacts;

#[cfg(feature = "existing-business")]
impl EcommerceListingFactsPort for StaffRemainingEcommerceFacts {
    fn read_ecommerce_listing<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<OperationalTargetFacts>, BusinessError> {
        Box::pin(async move {
            let plan = ecommerce_plan(RD_LISTING).ok_or_else(|| {
                PgTransactionError::Business(facts_unavailable())
            })?;
            let sql = renumber(plan.sql);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(target_id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(facts_unavailable()))?;
            row.map(|row| {
                Ok::<OperationalTargetFacts, BusinessError>(OperationalTargetFacts {
                    company_id: row
                        .try_get("company_id")
                        .map_err(|_| facts_unavailable())?,
                    branch_id: None,
                    department_id: None,
                    version: row.try_get("version").map_err(|_| facts_unavailable())?,
                })
            })
            .transpose()
            .map_err(PgTransactionError::from)
        })
    }
}

/// Staff marketing-asset facts: the registered Marketing read
/// (`RD_ATTACHMENT_FACT_ASSET`, binds `[target_id, company_id]`).
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffRemainingMarketingFacts;

#[cfg(feature = "existing-business")]
impl MarketingAssetFactsPort for StaffRemainingMarketingFacts {
    fn read_marketing_asset<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<MarketingAssetFacts>, BusinessError> {
        Box::pin(async move {
            let plan = marketing_plan(RD_ATTACHMENT_FACT_ASSET).ok_or_else(|| {
                PgTransactionError::Business(facts_unavailable())
            })?;
            let sql = renumber(plan.sql);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(target_id)
                .bind(company_id)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(facts_unavailable()))?;
            row.map(|row| {
                Ok::<MarketingAssetFacts, BusinessError>(MarketingAssetFacts {
                    target: OperationalTargetFacts {
                        company_id: row
                            .try_get("company_id")
                            .map_err(|_| facts_unavailable())?,
                        branch_id: row
                            .try_get("branch_id")
                            .map_err(|_| facts_unavailable())?,
                        department_id: row
                            .try_get("department_id")
                            .map_err(|_| facts_unavailable())?,
                        version: row.try_get("version").map_err(|_| facts_unavailable())?,
                    },
                    kind: row.try_get("kind").map_err(|_| facts_unavailable())?,
                })
            })
            .transpose()
            .map_err(PgTransactionError::from)
        })
    }
}

// PMS owner (`native_read_sql.rs` kinds `pms_rd_attachment_owner_fact`
// and `pms_rd_attachment_property_owner`): the PMS registry is not
// re-exported on its public surface, so the two statements are carried
// verbatim here (composition precedent in `pms_night_audit_guard`),
// binds `[target_id, company_id]`.
#[cfg(feature = "existing-business")]
const SQL_PMS_KIND_OWNER: &str = "SELECT p.company_id,p.branch_id,NULL::text department_id,r.version,r.kind FROM pms_records r JOIN pms_properties p ON p.id=r.property_id WHERE r.id=? AND p.company_id=?";
#[cfg(feature = "existing-business")]
const SQL_PMS_PROPERTY_OWNER: &str = "SELECT company_id,branch_id,NULL::text department_id,version FROM pms_properties WHERE id=? AND company_id=?";

#[cfg(feature = "existing-business")]
async fn read_pms_owner(
    c: &mut PgConnection,
    sql: &'static str,
    query: &FinanceOperationsOwnerQuery,
) -> Result<Option<FinanceOperationsOwnerFacts>, BusinessError> {
    let sql = renumber(sql);
    let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(&query.target_id)
        .bind(&query.company_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| facts_unavailable())?;
    row.map(|row| {
        Ok::<FinanceOperationsOwnerFacts, BusinessError>(FinanceOperationsOwnerFacts {
            company_id: row.try_get("company_id").map_err(|_| facts_unavailable())?,
            branch_id: row.try_get("branch_id").map_err(|_| facts_unavailable())?,
            department_id: row
                .try_get("department_id")
                .map_err(|_| facts_unavailable())?,
            version: row.try_get("version").map_err(|_| facts_unavailable())?,
            kind: row.try_get("kind").unwrap_or(None),
            status: None,
            party_id: None,
            submitted_by: None,
        })
    })
    .transpose()
}

/// Staff PMS owner facts (kind and property reads above).
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffFinancePmsFacts;

#[cfg(feature = "existing-business")]
impl PmsOwnerFactsPort for StaffFinancePmsFacts {
    fn read_pms_kind_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError> {
        Box::pin(async move {
            read_pms_owner(c, SQL_PMS_KIND_OWNER, query)
                .await
                .map_err(PgTransactionError::from)
        })
    }

    fn read_pms_property_owner<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a FinanceOperationsOwnerQuery,
    ) -> PgWorkFuture<'a, Option<FinanceOperationsOwnerFacts>, BusinessError> {
        Box::pin(async move {
            read_pms_owner(c, SQL_PMS_PROPERTY_OWNER, query)
                .await
                .map_err(PgTransactionError::from)
        })
    }
}

/// Staff Quality-hold facts: delegates to the Quality owner's fenced
/// descriptor read on the caller's connection. Row presence is data,
/// not a grant; `department_id` is always `None` by construction and
/// is dropped here.
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffQualityHoldFacts;

#[cfg(feature = "existing-business")]
impl QualityHoldFactsPort for StaffQualityHoldFacts {
    fn read_quality_hold<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<QualityHoldFacts>, BusinessError> {
        Box::pin(async move {
            let company = CompanyId::new(company_id)
                .map_err(|_| PgTransactionError::Business(facts_unavailable()))?;
            let row = read_quality_attachment_descriptor(c, &company, "quality_hold", target_id).await?;
            Ok(row.map(|r| QualityHoldFacts {
                company_id: r.company_id,
                branch_id: r.branch_id,
                version: r.version,
            }))
        })
    }
}

/// Staff legal-item facts: the retained Legal owner access order
/// (`legalAccess(actor, id, permission)`) executed through the
/// owner's registered read plans on the caller's connection —
/// visibility first (`LEGAL_NOT_FOUND`), then for non-read
/// permissions the enabled gate (`LEGAL_DISABLED`), then for
/// `legal.edit` the editor gate (`LEGAL_EDITOR_REQUIRED`).
/// The Files-side permission precheck has already run before this
/// port is called; an unregistered purpose refuses
/// `ATTACHMENT_POLICY_UNKNOWN` instead of fabricating a scope.
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StaffLegalItemFacts;

#[cfg(feature = "existing-business")]
fn legal_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_NOT_FOUND",
        "Legal record is unavailable in your current scope.",
    )
}

#[cfg(feature = "existing-business")]
fn legal_disabled() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_DISABLED",
        "Legal is read-only until enabled for this Company.",
    )
}

#[cfg(feature = "existing-business")]
fn legal_editor_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "LEGAL_EDITOR_REQUIRED",
        "An editor membership is required.",
    )
}

#[cfg(feature = "existing-business")]
async fn legal_plan_exists(
    c: &mut PgConnection,
    kind: &str,
    values: &[serde_json::Value],
) -> Result<bool, BusinessError> {
    let planned = plan_legal_read(kind, values).map_err(|_| facts_unavailable())?;
    let sql = renumber(&planned.sql);
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for value in &planned.values {
        query = match value {
            serde_json::Value::String(text) => query.bind(text.clone()),
            serde_json::Value::Null => query.bind(Option::<String>::None),
            serde_json::Value::Number(number) => match number.as_i64() {
                Some(int) => query.bind(int),
                None => return Err(facts_unavailable()),
            },
            _ => return Err(facts_unavailable()),
        };
    }
    let row = query
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| facts_unavailable())?;
    Ok(row.is_some())
}

#[cfg(feature = "existing-business")]
impl LegalItemFactsPort for StaffLegalItemFacts {
    fn read_legal_item<'a>(
        &'a self,
        c: &'a mut PgConnection,
        query: &'a LegalItemQuery,
    ) -> PgWorkFuture<'a, FilesLegalItemFacts, BusinessError> {
        Box::pin(async move {
            if !matches!(
                query.purpose_key.as_str(),
                "legal_document" | "legal_portal_submission"
            ) {
                return Err(PgTransactionError::Business(BusinessError::invalid(
                    "ATTACHMENT_POLICY_UNKNOWN",
                    "This file purpose is not registered for the selected record and context.",
                )));
            }
            let text = |value: &str| serde_json::Value::String(value.to_owned());
            let opt_text = |value: &Option<String>| match value {
                Some(value) => serde_json::Value::String(value.clone()),
                None => serde_json::Value::Null,
            };
            // Plan-kind literals: the public surface re-exports
            // plan_legal_read + the enabled/edit consts but NOT the
            // visible-item consts (word-count 0 in
            // public/legal_read_plan.rs at HEAD 45301fd2f0); values
            // are the native_read_plan const values at HEAD (r72d
            // Option B precedent for the same gap).
            let kind = if query.role == "legal_requester" {
                "legal_rd_visible_item_request"
            } else {
                "legal_rd_visible_item"
            };
            let mut values = vec![
                text(&query.target_id),
                text(&query.company_id),
                opt_text(&query.branch_id),
                opt_text(&query.branch_id),
                opt_text(&query.department_id),
                opt_text(&query.department_id),
                text(&query.user_id),
            ];
            if query.role == "legal_requester" {
                values.push(text(&query.user_id));
            }
            let planned = plan_legal_read(kind, &values)
                .map_err(|_| PgTransactionError::Business(facts_unavailable()))?;
            let sql = renumber(&planned.sql);
            let mut read = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
            for value in &planned.values {
                read = match value {
                    serde_json::Value::String(text) => read.bind(text.clone()),
                    serde_json::Value::Null => read.bind(Option::<String>::None),
                    serde_json::Value::Number(number) => match number.as_i64() {
                        Some(int) => read.bind(int),
                        None => {
                            return Err(PgTransactionError::Business(facts_unavailable()));
                        }
                    },
                    _ => return Err(PgTransactionError::Business(facts_unavailable())),
                };
            }
            let row = read
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(facts_unavailable()))?
                .ok_or_else(|| PgTransactionError::Business(legal_not_found()))?;
            if query.permission != "legal.read"
                && !legal_plan_exists(c, LEGAL_RD_SETTINGS_ENABLED, &[text(&query.company_id)])
                    .await?
            {
                return Err(PgTransactionError::Business(legal_disabled()));
            }
            if query.permission == "legal.edit"
                && !legal_plan_exists(
                    c,
                    LEGAL_RD_MEMBER_EDIT_POINT,
                    &[text(&query.target_id), text(&query.user_id)],
                )
                .await?
            {
                return Err(PgTransactionError::Business(legal_editor_required()));
            }
            let facts = FilesLegalItemFacts {
                company_id: row
                    .try_get("company_id")
                    .map_err(|_| facts_unavailable())?,
                branch_id: row
                    .try_get("branch_id")
                    .map_err(|_| facts_unavailable())?,
                department_id: row
                    .try_get("department_id")
                    .map_err(|_| facts_unavailable())?,
                version: i64::from(
                    row.try_get::<i32, _>("version")
                        .map_err(|_| facts_unavailable())?,
                ),
            };
            Ok(facts)
        })
    }
}

/// Staff dispatcher aggregate for media publications: real
/// current-assignment, portal-binding and publish-family reads,
/// fail-closed stubs for every other family (see module docs).
/// Stateless and pool-agnostic, like `StaffGenericBindPorts`.
#[cfg(feature = "existing-business")]
pub struct StaffAttachmentDispatcherPorts {
    current: StaffCurrentAssignmentFacts,
    inner: PortalDispatcherPorts,
    brand: StaffBrandFacts,
    product: StaffProductFacts,
    pos_product: StaffPosProductFacts,
    marketing: StaffMarketingCampaignFacts,
    remaining_ecommerce: StaffRemainingEcommerceFacts,
    remaining_marketing: StaffRemainingMarketingFacts,
    finance_pms: StaffFinancePmsFacts,
    quality: StaffQualityHoldFacts,
    staff_task: StaffTaskFilesOwnerBind,
    support: SupportTicketFilesBind,
    legal: StaffLegalItemFacts,
}

#[cfg(feature = "existing-business")]
impl StaffAttachmentDispatcherPorts {
    pub fn new() -> Self {
        Self {
            current: StaffCurrentAssignmentFacts::default(),
            inner: PortalDispatcherPorts::new(PortalPurchaseMode::Enforced),
            brand: StaffBrandFacts,
            product: StaffProductFacts,
            pos_product: StaffPosProductFacts,
            marketing: StaffMarketingCampaignFacts,
            remaining_ecommerce: StaffRemainingEcommerceFacts,
            remaining_marketing: StaffRemainingMarketingFacts,
            finance_pms: StaffFinancePmsFacts,
            quality: StaffQualityHoldFacts,
            staff_task: StaffTaskFilesOwnerBind,
            support: SupportTicketFilesBind::new(),
            legal: StaffLegalItemFacts,
        }
    }
}

#[cfg(feature = "existing-business")]
impl Default for StaffAttachmentDispatcherPorts {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "existing-business")]
macro_rules! unavailable_port {
    ($assoc:ident, $name:ident) => {
        type $assoc = UnavailableFacts;
        fn $name(&self) -> &Self::$assoc {
            self.inner.$name()
        }
    };
}

#[cfg(feature = "existing-business")]
impl AttachmentDispatcherPorts for StaffAttachmentDispatcherPorts {
    type CurrentAssignment = StaffCurrentAssignmentFacts;
    fn current_assignment(&self) -> &Self::CurrentAssignment {
        &self.current
    }
    type PortalBinding = PgPortalBindingFacts;
    fn portal_binding(&self) -> &Self::PortalBinding {
        self.inner.portal_binding()
    }
    unavailable_port!(PortalSocial, portal_social);
    unavailable_port!(PortalIncident, portal_incident);
    unavailable_port!(SensitivePeoplePayroll, sensitive_people_payroll);
    unavailable_port!(SensitiveTalent, sensitive_talent);
    unavailable_port!(SensitiveLearning, sensitive_learning);
    unavailable_port!(SensitiveBenefits, sensitive_benefits);
    unavailable_port!(SensitiveEvaluation, sensitive_evaluation);
    unavailable_port!(Finance, finance);
    unavailable_port!(FinancePos, finance_pos);
    type FinancePms = StaffFinancePmsFacts;
    fn finance_pms(&self) -> &Self::FinancePms {
        &self.finance_pms
    }
    unavailable_port!(FinanceOvertime, finance_overtime);
    unavailable_port!(FinanceTimeEntry, finance_time_entry);
    unavailable_port!(FinanceOrganization, finance_organization);
    unavailable_port!(FinanceIam, finance_iam);
    unavailable_port!(FinanceRelease, finance_release);
    unavailable_port!(FinanceProvision, finance_provision);
    unavailable_port!(FinanceProvisioning, finance_provisioning);
    unavailable_port!(RemainingTransfer, remaining_transfer);
    unavailable_port!(RemainingModuleScoped, remaining_module_scoped);
    unavailable_port!(RemainingCommerce, remaining_commerce);
    unavailable_port!(RemainingBillMatch, remaining_bill_match);
    unavailable_port!(RemainingQualitySpec, remaining_quality_spec);
    type RemainingEcommerce = StaffRemainingEcommerceFacts;
    fn remaining_ecommerce(&self) -> &Self::RemainingEcommerce {
        &self.remaining_ecommerce
    }
    type RemainingMarketing = StaffRemainingMarketingFacts;
    fn remaining_marketing(&self) -> &Self::RemainingMarketing {
        &self.remaining_marketing
    }
    unavailable_port!(RemainingManufacturing, remaining_manufacturing);
    unavailable_port!(Messaging, messaging);
    type Legal = StaffLegalItemFacts;
    fn legal(&self) -> &Self::Legal {
        &self.legal
    }
    unavailable_port!(Leave, leave);
    type PosProduct = StaffPosProductFacts;
    fn pos_product(&self) -> &Self::PosProduct {
        &self.pos_product
    }
    unavailable_port!(Delivery, delivery);
    unavailable_port!(PurchaseReceipt, purchase_receipt);
    unavailable_port!(Fulfillment, fulfillment);
    unavailable_port!(PurchaseOrderReceipt, purchase_order_receipt);
    type Quality = StaffQualityHoldFacts;
    fn quality(&self) -> &Self::Quality {
        &self.quality
    }
    unavailable_port!(Transit, transit);
    type Product = StaffProductFacts;
    fn product(&self) -> &Self::Product {
        &self.product
    }
    unavailable_port!(Project, project);
    unavailable_port!(CrmAccount, crm_account);
    unavailable_port!(CrmOpportunity, crm_opportunity);
    type Marketing = StaffMarketingCampaignFacts;
    fn marketing(&self) -> &Self::Marketing {
        &self.marketing
    }
    type Support = SupportTicketFilesBind;
    fn support(&self) -> &Self::Support {
        &self.support
    }
    unavailable_port!(Employee, employee);
    unavailable_port!(ExpenseClaim, expense_claim);
    unavailable_port!(ExpensePayment, expense_payment);
    unavailable_port!(InvoicePayment, invoice_payment);
    type StaffTask = StaffTaskFilesOwnerBind;
    fn staff_task(&self) -> &Self::StaffTask {
        &self.staff_task
    }
    unavailable_port!(Social, social);
    type Brand = StaffBrandFacts;
    fn brand(&self) -> &Self::Brand {
        &self.brand
    }
    unavailable_port!(Asset, asset);
    unavailable_port!(Records, records);
    unavailable_port!(Generic, generic);
}

/// Enrichment source refusal: decode, parse or source failures
/// fail closed here, never as an empty grant.
#[cfg(feature = "existing-business")]
fn enrichment_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MEDIA_PUBLICATION_ACTOR_ENRICHMENT_UNAVAILABLE",
        "The publication dispatch actor source is not bound.",
    )
}

/// Retained missing-assignment refusal (domain
/// `effective_attachment_actor`): no current assignment row, or the
/// assignment does not apply to the resolved workspace.
#[cfg(feature = "existing-business")]
fn assignment_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        "The file owner is unavailable in your current work role.",
    )
}

#[cfg(feature = "existing-business")]
fn biz(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => enrichment_unavailable(),
    }
}

#[cfg(feature = "existing-business")]
pub(crate) fn string_list(text: &str) -> Result<Vec<String>, BusinessError> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|_| enrichment_unavailable())?;
    value
        .as_array()
        .ok_or_else(enrichment_unavailable)?
        .iter()
        .map(|item| {
            item.as_str()
                .map(str::to_owned)
                .ok_or_else(enrichment_unavailable)
        })
        .collect()
}

#[cfg(feature = "existing-business")]
pub(crate) fn work_scope(kind: &str) -> Result<WorkScopeKind, BusinessError> {
    match kind {
        "holding" => Ok(WorkScopeKind::Holding),
        "branch" => Ok(WorkScopeKind::Branch),
        "department" => Ok(WorkScopeKind::Department),
        _ => Err(enrichment_unavailable()),
    }
}

// Identity current-assignment read keyed by the bridge actor: the
// `pc_current_assignment_policy` statement with the role and
// scope-node predicates removed (role/scope are outputs here,
// selected from the row and checked with `assignment_applies`
// against the slug-resolved workspace), the active/principal
// predicates and the published-role permission subquery verbatim.
// Binds `[assignment_id, company_id, user_id, now, now]`.
#[cfg(feature = "existing-business")]
const SQL_ENRICH_ASSIGNMENT: &str = "SELECT a.role,a.scope_kind,a.scope_node_id,a.modules_json::text AS modules_json,a.version::bigint version,a.valid_from,a.valid_until,a.revoked_at, COALESCE((SELECT v.permissions_json FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=a.role AND r.company_id IN ('*',a.company_id) AND r.status='active' ORDER BY (r.company_id=a.company_id) DESC LIMIT 1),'[]'::jsonb)::text role_permissions FROM assignments a WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND iam_assignment_active(a.id,$4) AND iam_principal_active(a.user_id,a.company_id,$5) FOR SHARE OF a";
#[cfg(feature = "existing-business")]
const SQL_MEMBER_PERSON: &str =
    "SELECT person_id FROM iam_members WHERE company_id=$1 AND user_id=$2";
#[cfg(feature = "existing-business")]
const SQL_FALLBACK_PERSON: &str = "SELECT id FROM hr_people WHERE company_id=$1 AND user_id=$2 AND merged_into_id IS NULL ORDER BY id LIMIT 2";
#[cfg(feature = "existing-business")]
const SQL_PERSON_ALIASES: &str =
    "SELECT user_id FROM iam_members WHERE company_id=$1 AND person_id=$2 ORDER BY user_id";
#[cfg(feature = "existing-business")]
const SQL_HR_SEAT: &str = "SELECT person_id,version::bigint version FROM authority_seats WHERE company_id=$1 AND kind='hr' AND scope_id=$1 AND person_id IS NOT NULL AND effective_at<=$2";
#[cfg(feature = "existing-business")]
const SQL_HR_PERSON: &str =
    "SELECT user_id,status,merged_into_id FROM hr_people WHERE company_id=$1 AND id=$2";
#[cfg(feature = "existing-business")]
const SQL_HR_ANY_ENGAGEMENT: &str =
    "SELECT EXISTS(SELECT 1 FROM hr_engagements WHERE company_id=$1 AND person_id=$2 AND status='active')";
#[cfg(feature = "existing-business")]
const SQL_SAME_PERSON: &str = "SELECT COALESCE(iam_same_person($1,$2,$3),false)";

/// Person aliases exactly as the Identity effective-authority read
/// derives them: the member's person (else the People fallback by
/// user), every member user of that person, request user first.
#[cfg(feature = "existing-business")]
pub(crate) async fn person_user_ids(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
) -> Result<Vec<String>, BusinessError> {
    let member_person = sqlx::query_scalar::<_, Option<String>>(SQL_MEMBER_PERSON)
        .bind(company_id)
        .bind(user_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| enrichment_unavailable())?
        .flatten();
    let person = match member_person {
        Some(person) => Some(person),
        None => {
            let rows = sqlx::query_scalar::<_, String>(SQL_FALLBACK_PERSON)
                .bind(company_id)
                .bind(user_id)
                .fetch_all(&mut *c)
                .await
                .map_err(|_| enrichment_unavailable())?;
            if rows.len() > 1 {
                return Err(enrichment_unavailable());
            }
            rows.into_iter().next()
        }
    };
    let aliases = match &person {
        Some(person) => {
            sqlx::query_scalar::<_, String>(SQL_PERSON_ALIASES)
                .bind(company_id)
                .bind(person)
                .fetch_all(&mut *c)
                .await
                .map_err(|_| enrichment_unavailable())?
        }
        None => Vec::new(),
    };
    let mut ids = vec![user_id.to_owned()];
    for alias in aliases {
        if !ids.contains(&alias) {
            ids.push(alias);
        }
    }
    Ok(ids)
}

/// HR-appointment predicate of the Identity effective-authority
/// evaluation (seat holder, active unmerged person with an active
/// engagement, same person as the requesting principal).
#[cfg(feature = "existing-business")]
pub(crate) async fn hr_appointment(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    now: i64,
) -> Result<bool, BusinessError> {
    let seat = sqlx::query(SQL_HR_SEAT)
        .bind(company_id)
        .bind(now)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| enrichment_unavailable())?;
    let Some(seat) = seat else {
        return Ok(false);
    };
    let person_id: String = seat.try_get("person_id").map_err(|_| enrichment_unavailable())?;
    let version: i64 = seat.try_get("version").map_err(|_| enrichment_unavailable())?;
    if version <= 0 {
        return Ok(false);
    }
    let person = sqlx::query(SQL_HR_PERSON)
        .bind(company_id)
        .bind(&person_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| enrichment_unavailable())?;
    let Some(person) = person else {
        return Ok(false);
    };
    let person_user: Option<String> = person
        .try_get("user_id")
        .map_err(|_| enrichment_unavailable())?;
    let status: String = person.try_get("status").map_err(|_| enrichment_unavailable())?;
    let merged: Option<String> = person
        .try_get("merged_into_id")
        .map_err(|_| enrichment_unavailable())?;
    let Some(person_user) = person_user else {
        return Ok(false);
    };
    if status != "active" || merged.is_some() {
        return Ok(false);
    }
    let engaged = sqlx::query_scalar::<_, bool>(SQL_HR_ANY_ENGAGEMENT)
        .bind(company_id)
        .bind(&person_id)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| enrichment_unavailable())?;
    if !engaged {
        return Ok(false);
    }
    sqlx::query_scalar::<_, bool>(SQL_SAME_PERSON)
        .bind(&person_user)
        .bind(user_id)
        .bind(company_id)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| enrichment_unavailable())
}

/// `PublicationActor`-keyed dispatch-actor enrichment (OC515
/// Step 1): every missing field is sourced from identity,
/// organization and people facts keyed by the bridge actor on the
/// caller's connection — never from browser input. `role`,
/// `scope_kind`/`assignment_scope` and the published-role
/// permission set (adjusted by the HR-appointment rule, exactly as
/// sealed-context admission evaluates it) come from the current
/// assignment row; branch/department IDs from the Organization
/// workspace resolution of the bridge slugs (slugs are not IDs);
/// `person_user_ids` from the member/person aliases; `email` stays
/// empty for staff actors.
#[cfg(feature = "existing-business")]
#[derive(Clone, Copy, Debug, Default)]
pub struct PublicationActorEnrichment;

#[cfg(feature = "existing-business")]
async fn enrich(
    c: &mut PgConnection,
    actor: &PublicationActor,
    now: i64,
) -> Result<AttachmentDispatchActor, BusinessError> {
    let holding = HoldingId::new(actor.holding_id.clone()).map_err(|_| enrichment_unavailable())?;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| enrichment_unavailable())?;
    let user = UserId::new(actor.user_id.clone()).map_err(|_| enrichment_unavailable())?;
    let assignment_id =
        AssignmentId::new(actor.assignment_id.clone()).map_err(|_| enrichment_unavailable())?;
    sqlx::query(
        "LOCK TABLE assignments,iam_roles,iam_role_revisions,iam_members IN SHARE MODE",
    )
    .execute(&mut *c)
    .await
    .map_err(|_| enrichment_unavailable())?;
    lock_hierarchy_sources(&mut *c).await.map_err(biz)?;
    let row = sqlx::query(SQL_ENRICH_ASSIGNMENT)
        .bind(&actor.assignment_id)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(now)
        .bind(now)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| enrichment_unavailable())?
        .ok_or_else(assignment_not_found)?;
    let role: String = row.try_get("role").map_err(|_| enrichment_unavailable())?;
    let scope_kind: String = row
        .try_get("scope_kind")
        .map_err(|_| enrichment_unavailable())?;
    let scope_node: Option<String> = row
        .try_get("scope_node_id")
        .map_err(|_| enrichment_unavailable())?;
    let modules_json: String = row
        .try_get("modules_json")
        .map_err(|_| enrichment_unavailable())?;
    let role_permissions: String = row
        .try_get("role_permissions")
        .map_err(|_| enrichment_unavailable())?;
    let fact = WorkAssignmentFact {
        id: assignment_id,
        user_id: user,
        company_id: company.clone(),
        role: role.clone(),
        modules: string_list(&modules_json)?,
        scope_kind: work_scope(&scope_kind)?,
        scope_node_id: scope_node
            .map(RecordId::new)
            .transpose()
            .map_err(|_| enrichment_unavailable())?,
        version: row.try_get("version").map_err(|_| enrichment_unavailable())?,
        valid_from: row
            .try_get("valid_from")
            .map_err(|_| enrichment_unavailable())?,
        valid_until: row
            .try_get("valid_until")
            .map_err(|_| enrichment_unavailable())?,
        revoked: row
            .try_get::<Option<i64>, _>("revoked_at")
            .map_err(|_| enrichment_unavailable())?
            .is_some(),
    };
    let workspace = {
        let mut reader = PgOrganizationReader::new(holding, &mut *c);
        let context = if actor.branch_slug.is_none() && actor.department_slug.is_none() {
            read_company_context(&mut reader, &company).await.map_err(biz)?
        } else {
            let query = WorkspaceRouteQuery::new(
                actor.branch_slug.clone(),
                actor.department_slug.clone(),
                Some(actor.company_id.clone()),
            )?;
            resolve_workspace(&mut reader, &query)
                .await
                .map_err(biz)?
                .ok_or_else(assignment_not_found)?
        };
        WorkspaceLineageFact {
            company_id: context.company().company_id.clone(),
            branch_id: context.branch().map(|node| node.id.clone()),
            department_id: context.department().map(|node| node.id.clone()),
            branch_slug: context.branch().map(|node| node.slug.clone()),
            department_slug: context.department().map(|node| node.slug.clone()),
        }
    };
    if !assignment_applies(&fact, &workspace) {
        return Err(assignment_not_found());
    }
    let permissions = effective_authority_permissions(
        &role,
        &string_list(&role_permissions)?,
        hr_appointment(c, &actor.company_id, &actor.user_id, now).await?,
    );
    Ok(AttachmentDispatchActor {
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role,
        email: String::new(),
        branch_id: workspace.branch_id.map(|id| id.as_str().to_owned()),
        department_id: workspace.department_id.map(|id| id.as_str().to_owned()),
        permissions,
        modules: actor.modules.clone(),
        holding_id: actor.holding_id.clone(),
        assignment_scope: scope_kind.clone(),
        scope_kind,
        person_user_ids: person_user_ids(c, &actor.company_id, &actor.user_id).await?,
    })
}

#[cfg(feature = "existing-business")]
impl PublicationDispatchActorPort for PublicationActorEnrichment {
    fn dispatch_actor<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a PublicationActor,
        now: i64,
    ) -> PgWorkFuture<'a, AttachmentDispatchActor, BusinessError> {
        Box::pin(async move { enrich(c, actor, now).await.map_err(PgTransactionError::from) })
    }
}

#[cfg(all(test, feature = "existing-business"))]
mod tests {
    use super::*;

    fn assert_current_port<T: CurrentAssignmentFactsPort>() {}

    #[test]
    fn staff_ports_construct_with_fail_closed_stubs() {
        assert_current_port::<StaffCurrentAssignmentFacts>();
        fn assert_brand<T: BrandFactsPort>() {}
        fn assert_product<T: ProductFactsPort>() {}
        fn assert_pos<T: PosProductImageFactsPort>() {}
        fn assert_marketing<T: MarketingCampaignFactsPort>() {}
        fn assert_ecommerce<T: EcommerceListingFactsPort>() {}
        fn assert_asset<T: MarketingAssetFactsPort>() {}
        fn assert_pms<T: PmsOwnerFactsPort>() {}
        fn assert_legal<T: LegalItemFactsPort>() {}
        assert_brand::<StaffBrandFacts>();
        assert_product::<StaffProductFacts>();
        assert_pos::<StaffPosProductFacts>();
        assert_marketing::<StaffMarketingCampaignFacts>();
        assert_ecommerce::<StaffRemainingEcommerceFacts>();
        assert_asset::<StaffRemainingMarketingFacts>();
        assert_pms::<StaffFinancePmsFacts>();
        let ports = StaffAttachmentDispatcherPorts::new();
        // Real reads are bound with their exact per-port types.
        let _current: &StaffCurrentAssignmentFacts = ports.current_assignment();
        let _binding: &PgPortalBindingFacts = ports.portal_binding();
        let _brand: &StaffBrandFacts = ports.brand();
        let _product: &StaffProductFacts = ports.product();
        let _pos_product: &StaffPosProductFacts = ports.pos_product();
        let _marketing: &StaffMarketingCampaignFacts = ports.marketing();
        let _ecommerce: &StaffRemainingEcommerceFacts = ports.remaining_ecommerce();
        let _asset: &StaffRemainingMarketingFacts = ports.remaining_marketing();
        let _pms: &StaffFinancePmsFacts = ports.finance_pms();
        assert_legal::<StaffLegalItemFacts>();
        let _legal: &StaffLegalItemFacts = ports.legal();
        // Every other family accessor returns the shared
        // fail-closed stub (same instance for all families).
        assert!(std::ptr::eq(ports.generic(), ports.records()));
        assert!(std::ptr::eq(ports.finance(), ports.records()));
        assert!(std::ptr::eq(
            ports.portal_social(),
            ports.sensitive_talent()
        ));
        // staff_task is now the distinct real bind (R7T8W31 draft);
        // remaining_commerce stays on the shared fail-closed stub.
        assert!(std::ptr::eq(ports.remaining_commerce(), ports.records()));
        let _default = StaffAttachmentDispatcherPorts::default();
    }

    #[test]
    fn renumber_mirrors_positional_placeholders() {
        assert_eq!(renumber("SELECT 1"), "SELECT 1");
        assert_eq!(
            renumber("SELECT * FROM t WHERE id=? AND company_id=?"),
            "SELECT * FROM t WHERE id=$1 AND company_id=$2"
        );
        assert_eq!(renumber("? ? ?"), "$1 $2 $3");
    }

    #[test]
    fn string_list_decodes_only_string_arrays() {
        assert_eq!(string_list("[\"a\",\"b\"]").unwrap(), ["a", "b"]);
        assert_eq!(string_list("[]").unwrap(), Vec::<String>::new());
        for bad in ["", "{}", "[1]", "\"a\"", "not json"] {
            let error = string_list(bad).unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable, "{bad}");
            assert_eq!(error.code, "MEDIA_PUBLICATION_ACTOR_ENRICHMENT_UNAVAILABLE");
        }
    }

    #[test]
    fn work_scope_accepts_only_the_three_kinds() {
        assert_eq!(work_scope("holding").unwrap(), WorkScopeKind::Holding);
        assert_eq!(work_scope("branch").unwrap(), WorkScopeKind::Branch);
        assert_eq!(
            work_scope("department").unwrap(),
            WorkScopeKind::Department
        );
        assert_eq!(
            work_scope("platform").unwrap_err().code,
            "MEDIA_PUBLICATION_ACTOR_ENRICHMENT_UNAVAILABLE"
        );
    }

    #[test]
    fn enrichment_refuses_with_the_named_gap_error() {
        let error = enrichment_unavailable();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "MEDIA_PUBLICATION_ACTOR_ENRICHMENT_UNAVAILABLE");
        assert_eq!(
            error.message,
            "The publication dispatch actor source is not bound."
        );
        let _enrichment = PublicationActorEnrichment::default();
    }

    #[test]
    fn aggregate_satisfies_the_dispatcher_ports_bound() {
        fn assert_ports<P: AttachmentDispatcherPorts>() {}
        assert_ports::<StaffAttachmentDispatcherPorts>();
    }
}
