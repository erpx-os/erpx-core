//! Composition binding for the Work Projection domain probe.
//!
//! `DomainWorkProbe` is implemented here group by group: a method whose
//! owner binding has not landed yet returns `WORK_PROBE_UNAVAILABLE`, so
//! the snapshot degrades that source by its exact label — never a faked
//! empty success. Wired methods resolve actor, People and purchase facts
//! on the caller's serializable Holding transaction through the same
//! composition ports the owner HTTP assemblies use.

use erpx_benefits_server::public::benefit_work::benefit_work;
use erpx_benefits_server::public::workspace::PgBenefitsWorkspaceRead;
use erpx_collaboration_server::public::collaboration_work::{
    ActionWork, ActionWorkInput, action_cards_statement, action_work,
};
use erpx_commerce_server::public::order_flow::{
    CommerceEnforcementMode, CommerceFlowActor, CommercePurchasedAccess, PgCommerceOrderFlowFacts,
    require_order_flow_read,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CompanyPurchaseReadPort, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, current_package_catalogue,
};
use erpx_crm_server::public::crm_work::{
    CrmSalesPurchase, PgCrmWork, crm_work, filter_crm_work_entries,
};
use erpx_crm_server::public::native_read_workspace_sql::read_statement as crm_read_statement;
use erpx_customer_authority_server::public::access::AccessActor;
use erpx_customer_authority_server::public::duplicates::DuplicateReviewRow;
use erpx_customer_authority_server::public::identity::IdentityChangeRow;
use erpx_field_service_server::public::field_financial_work::{
    FieldFinancialKind, FieldFinancialPurchaseAccess, FieldFinancialWorkActor,
    lock_field_financial_work_sources, read_field_financial_work_rows,
};
use erpx_field_service_server::public::work::FieldServiceWorkItem;
use erpx_finance_server::public::finance_expansion_work::{
    FinanceExpansionPurchaseCapability, FinanceExpansionWorkActor,
    FinanceExpansionWorkPurchaseAccess, read_finance_expansion_work_bundle,
};
use erpx_finance_server::public::refund_work::{
    RefundSourcePurchaseFact, RefundWorkActor, RefundWorkPurchaseAccess, read_refund_work_rows,
};
use erpx_finance_server::public::supplier_batch_work::{
    SupplierBatchPurchaseAccess, SupplierBatchWorkActor, read_supplier_batch_work_rows,
    supplier_batch_work_items,
};
use erpx_identity_access_server::public::control_read_plan::SQL_PROJECT_CURRENT_WORK_AUTHORITY;
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_inventory_server::public::landed_cost_work::{
    LandedCostSourceAccess, LandedCostWorkActor, landed_cost_work_item, read_landed_cost_work_rows,
};
use erpx_inventory_server::public::stock_count_work::{
    StockCountSourceAccess, StockCountWorkActor, read_stock_count_work_rows,
};
use erpx_inventory_server::public::transfer_work::{
    TransferSourceAccess, TransferWorkActor, read_transfer_work_rows,
};
use erpx_inventory_server::public::transit_work::{
    TransitSourceAccess, TransitWorkActor, read_transit_work_rows, transit_work_item,
};
use erpx_learning_server::public::learning::AssignmentRow;
use erpx_learning_server::public::learning::LearningReadRepository as _LearningReadRepo;
use erpx_legal_server::public::legal_work::{
    LegalWorkActor, LegalWorkScope, LegalWorkVariant, filter_legal_work_rows, read_legal_work_rows,
};
use erpx_manufacturing_server::public::manufacturing_work::{
    ManufacturingOrderPurchase, ManufacturingWorkPurchases, PgManufacturingWork,
    manufacturing_work, manufacturing_work_items,
};
use erpx_manufacturing_server::public::native_command::PLAN_PURCHASE_WORKSPACE_RECORDS;
use erpx_marketing_server::public::lead_candidate::MarketingLeadCandidateRow;
use erpx_operations_server::public::field_exceptions::{
    Actor as ExceptionActor, ExceptionWork, exception_work,
};
use erpx_people_payroll_server::public::expense_approval::PgExpenseApprovalFull;
use erpx_people_payroll_server::public::expense_work::{
    ExpenseWorkActor, ExpenseWorkPurchase, read_expense_work_rows,
};
use erpx_people_payroll_server::public::leave_approval::PgLeaveApprovalFull;
use erpx_people_payroll_server::public::leave_work::{
    LeaveWorkActor, LeaveWorkPurchase, read_leave_work_rows,
};
use erpx_people_payroll_server::public::overtime_work::{
    OvertimeWorkActor, OvertimeWorkPurchase, overtime_work_item, read_overtime_work_rows,
};
use erpx_people_payroll_server::public::people_lifecycle_work::{
    PeopleLifecycleReviewPort, PeopleLifecycleReviewRow, PeopleLifecycleWorkActor,
    filter_people_lifecycle_items, read_people_lifecycle_work_items,
};
use erpx_people_payroll_server::public::people_work_source::{
    PeopleWorkSourceActor, people_work_source_access,
};
use erpx_people_payroll_server::public::retirement_work::{
    RetirementWorkActor, filter_retirement_work_items, read_retirement_work_items,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, HoldingId, RecordId, TimestampMillis,
};
use erpx_pms_server::public::pms_work::{PgPmsWork, PmsFrontDeskPurchase, PmsWorkActor, pms_work};
use erpx_pos_server::public::native_room_charges::{
    ActorDecision, PackageDecision as RoomChargePackageDecision, PgRoomChargeReader,
    RoomChargeQuery, read as read_room_charges,
};
use erpx_pos_server::public::pos_work::{PgPosWork, PosSalesPurchase, pos_work, pos_work_items};
use erpx_procurement_server::public::procurement_work::{
    PgProcurementWork, ProcurementPurchasingAccess, ProcurementWorkActor, rfq_work, rfq_work_items,
    supplier_promise_work, supplier_promise_work_items,
};
use erpx_projects_server::public::project_handoff_work::{
    PgProjectHandoffWork, ProjectHandoffWorkActor, ProjectsHandoverPurchase, project_handoff_work,
};
use erpx_quality_server::public::quality_alert_queue::{
    QualityAlertQueueQuery, read_quality_alert_queue,
};
use erpx_quality_server::public::quality_read::QualityHold;
use erpx_sales_server::public::customer_followup_work::{
    FollowupActor, PgCustomerFollowupWork, customer_followup_work,
};
use erpx_support_server::public::incident::{IncidentActor, IncidentPermissions, IncidentWorkItem};
use erpx_support_server::public::session::{SessionActor, SessionPermissions};
use erpx_support_server::public::sla_alert_work::{SlaAlertWorkScope, load_sla_alert_work};
use erpx_support_server::public::sla_policy_read::{
    PgSlaPolicyRead, SlaPolicyReadScope, read_policy_work,
};
use erpx_support_server::public::support_work_ports::{
    PgIncidentPorts, PgTicketPorts,
};
use erpx_support_server::public::ticket::{TicketActor, TicketPermissions, TicketWorkItem};
use erpx_talent_server::public::talent_work::{
    PgTalentWork, TalentApplicationsPurchase, talent_work, talent_work_items,
};
use erpx_work_projection_server::public::other_flow_work::{
    OtherFlowKind, OtherFlowResolved, OtherFlowWorkRow,
};
use erpx_work_projection_server::public::work_capability_probes::{
    PeopleEnforcementMode, people_package_enforcement_mode,
};
use erpx_work_projection_server::public::work_snapshot_read::{
    BenefitWorkRows, CrmWorkPresentationRow, CustomerAccessWorkRows,
    CustomerFollowupWorkPresentationRow, DomainWorkProbe, EmployeeRequestWorkPresentationRow,
    ExpenseWorkRow, FieldFinancialWorkRows, FinanceExpansionWorkRows,
    LandedCostWorkPresentationRow, LeaveWorkRow, LegalApprovalWorkRow, LegalAssignedTaskWorkRow,
    LegalWorkRow, LegalWorkRows, ManufacturingWorkPresentationRow, OvertimeWorkPresentationRow,
    PeopleLifecycleWorkPresentationRow, PmsWorkPresentationRow, PmsWorkPurchaseTransport,
    PmsWorkRows, PosWorkPresentationRow, PosWorkRows, ProjectHandoffWorkPresentationRow,
    QualityAlertWorkRow, RefundWorkRows, RetirementWorkPresentationRow, RfqWorkPresentationRow,
    StaffTaskWorkRow, StockCountWorkRow, SupplierBatchWorkPresentationRow, SupplierBillWorkRows,
    SupplierPromiseWorkPresentationRow, SupportAlertWorkRows, TalentWorkPresentationRow,
    TransferWorkRow, TransitWorkPresentationRow,
};
use erpx_work_projection_server::public::work_snapshot_sources::{
    BenefitElectionWorkRow, SupportAlertWorkRow as WpSupportAlertWorkRow,
};
use erpx_workflow_server::public::flow_work::EnrichedFlowFact;
use sqlx::{PgConnection, Row};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn unavailable<T>() -> Result<T, PgTransactionError<BusinessError>> {
    Err(BusinessError::new(
        FailureKind::Unavailable,
        "WORK_PROBE_UNAVAILABLE",
        "This Work source binding has not landed in composition yet.",
    )
    .into())
}

/// Resolve purchased axes for `capabilities` across `purposes` on the
/// caller's connection. Each entry is `(capability, purpose, allowed)` with
/// the retained mode semantics: disabled/shadow permit observationally,
/// enforced requires the Company grant. Returns one row per pair.
async fn purchase_axes(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    capabilities: &[&str],
    purposes: &[CapabilityPurpose],
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<Vec<(String, CapabilityPurpose, bool)>, Error> {
    let catalogue = current_package_catalogue()?;
    let mut values = Vec::new();
    for purpose in purposes {
        let mut reader =
            PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue);
        let inspection = reader
            .inspect(
                &PurchaseRequest {
                    capabilities: capabilities.iter().map(|cap| (*cap).to_owned()).collect(),
                    purpose: *purpose,
                    mode,
                },
                now,
            )
            .await?;
        for capability in capabilities {
            let allowed = inspection
                .access
                .iter()
                .find(|access| access.capability == *capability)
                .is_some_and(|access| access.allowed_by_mode);
            values.push(((*capability).to_owned(), *purpose, allowed));
        }
    }
    Ok(values)
}

fn axis(
    values: &[(String, CapabilityPurpose, bool)],
    capability: &str,
    purpose: CapabilityPurpose,
) -> bool {
    values
        .iter()
        .find(|(cap, kept, _)| cap == capability && *kept == purpose)
        .is_some_and(|(_, _, allowed)| *allowed)
}

/// Commerce-origin adapter for the Quality purchase-source resolver:
/// maps the quality hold image 1:1 onto the commerce origin image
/// (spec fields dropped, as retained) and delegates to the landed
/// commerce PG port on the caller's connection.
struct QualityOriginAdapter(
    erpx_commerce_server::public::quality_hold_origin::PgQualityHoldOriginResolver,
);

impl erpx_quality_server::public::quality_purchase_source::QualityOriginResolver
    for QualityOriginAdapter
{
    fn origin<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        root: &'a erpx_quality_server::public::quality_purchase_source::QualityHoldImage,
    ) -> erpx_quality_server::public::quality_purchase_source::QualityPurchaseFuture<
        'a,
        Option<erpx_quality_server::public::quality_purchase_source::QualityOriginHit>,
        BusinessError,
    > {
        Box::pin(async move {
            let image = erpx_commerce_server::public::quality_hold_origin::QualityHoldOriginImage {
                id: root.id.clone(),
                company_id: root.company_id.clone(),
                branch_id: root.branch_id.clone(),
                warehouse_id: root.warehouse_id.clone(),
                product_id: root.product_id.clone(),
                lot_id: root.lot_id.clone(),
                source_type: root.source_type.clone(),
                source_id: root.source_id.clone(),
                created_by: root.created_by.clone(),
                held_quantity_milli: root.held_quantity_milli,
            };
            match self.0.origin(unit, &image).await {
                Ok(hit) => Ok(hit.map(|hit| {
                    erpx_quality_server::public::quality_purchase_source::QualityOriginHit {
                        kind: hit.kind,
                        witness: hit.witness,
                    }
                })),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "QUALITY_ORIGIN_UNAVAILABLE",
                    "The Quality origin read is unavailable.",
                )),
            }
        })
    }
}

/// Pre-resolved capability axes for the Quality purchase-source
/// resolver, preloaded in the caller's unit via the commercial
/// reader (one revision per call, stamped on every capability;
/// `supply.quality`'s entry is the retained revision source).
/// Unresolved capabilities fail closed (not purchased).
struct PreparedQualityAxes {
    axes: std::collections::BTreeMap<
        String,
        erpx_quality_server::public::quality_purchase_source::CapabilityAxes,
    >,
    revision: String,
}

impl erpx_quality_server::public::quality_purchase_source::PurchaseAxesResolver
    for PreparedQualityAxes
{
    fn purchased(
        &self,
        capability: &str,
    ) -> erpx_quality_server::public::quality_purchase_source::CapabilityAxes {
        self.axes.get(capability).copied().unwrap_or(
            erpx_quality_server::public::quality_purchase_source::CapabilityAxes {
                new_work: false,
                settle_existing: false,
                history: false,
            },
        )
    }

    fn quality_revision(&self) -> String {
        self.revision.clone()
    }
}

/// The retained Finance current-assignment scope verdict
/// (`FINANCE_RD_SOURCE_ACCESS_SCOPE`): the selected assignment must still
/// be active for this user/role/company/scope with `finance.read`.
async fn finance_current_scope(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
) -> Result<bool, Error> {
    let statement = erpx_finance_server::public::native_finance_read::read_statement(
        "finance_rd_source_access_scope",
    )
    .ok_or_else(|| -> Error { unavailable::<()>().unwrap_err() })?;
    let mut sql = String::with_capacity(statement.sql.len() + 16);
    let mut index = 0usize;
    for ch in statement.sql.chars() {
        if ch == '?' {
            index += 1;
            sql.push('$');
            sql.push_str(&index.to_string());
        } else {
            sql.push(ch);
        }
    }
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(assignment.id.as_str())
        .bind(current.user_id().as_str())
        .bind(assignment.role.as_str())
        .bind(workspace.company_id.as_str())
        .bind(workspace.branch_id.as_ref().map(|id| id.as_str()))
        .bind(workspace.department_id.as_ref().map(|id| id.as_str()))
        .fetch_one(connection)
        .await?;
    Ok(row.try_get::<bool, _>("allowed")?)
}

/// Asia/Bangkok civil date (`YYYY-MM-DD`) for a UTC instant: fixed UTC+7,
/// no DST transitions in the retained rollout.
fn bangkok_today(now: TimestampMillis) -> String {
    let shifted_ms = now.get() + 7 * 3_600_000;
    let days = shifted_ms.div_euclid(86_400_000);
    // civil_from_days (Howard Hinnant's algorithm), proleptic Gregorian.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}")
}

/// Granted-decision axes (TS `codes[purpose] === "GRANTED"`), independent
/// of enforcement mode — the document-history capability selection reads
/// grants, then checks the selected capability against the mode.
async fn purchase_grants(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    capabilities: &[&str],
    mode: PackageEnforcementMode,
    now: TimestampMillis,
) -> Result<Vec<(String, bool)>, Error> {
    let catalogue = current_package_catalogue()?;
    let mut reader =
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), connection, &catalogue);
    let inspection = reader
        .inspect(
            &PurchaseRequest {
                capabilities: capabilities.iter().map(|cap| (*cap).to_owned()).collect(),
                purpose: CapabilityPurpose::History,
                mode,
            },
            now,
        )
        .await?;
    Ok(capabilities
        .iter()
        .map(|capability| {
            let granted = inspection
                .access
                .iter()
                .find(|access| access.capability == *capability)
                .is_some_and(|access| {
                    access.decision.code
                        == erpx_commercial_server::public::purchases::PackageDecisionCode::Granted
                });
            ((*capability).to_owned(), granted)
        })
        .collect())
}

/// One retained document-history probe (`[id, companyId]` binds): the
/// obligation's source document selects its history capability.
async fn document_history_probe(
    connection: &mut PgConnection,
    kind: &str,
    id: &str,
    company_id: &str,
) -> Result<bool, Error> {
    let statement = erpx_finance_server::public::native_finance_read::read_statement(kind)
        .ok_or_else(|| -> Error { unavailable::<()>().unwrap_err() })?;
    let mut sql = String::with_capacity(statement.sql.len() + 8);
    let mut index = 0usize;
    for ch in statement.sql.chars() {
        if ch == '?' {
            index += 1;
            sql.push('$');
            sql.push_str(&index.to_string());
        } else {
            sql.push(ch);
        }
    }
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company_id)
        .fetch_optional(connection)
        .await?;
    Ok(row.is_some())
}

/// Development-rollout package enforcement switch, mirroring the retained
/// `development_package_enforcement` helper: invalid values fail closed
/// and non-disabled modes stay local-only.
pub(crate) fn package_mode(key: &str) -> Result<PackageEnforcementMode, BusinessError> {
    let raw = std::env::var(key).unwrap_or_else(|_| "disabled".to_owned());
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

fn axes_of(values: &[(String, CapabilityPurpose, bool)], capability: &str) -> (bool, bool, bool) {
    (
        axis(values, capability, CapabilityPurpose::NewWork),
        axis(values, capability, CapabilityPurpose::SettleExisting),
        axis(values, capability, CapabilityPurpose::History),
    )
}

fn conjunction(
    values: &[(String, CapabilityPurpose, bool)],
    capabilities: &[&str],
) -> (bool, bool, bool) {
    (
        capabilities
            .iter()
            .all(|cap| axis(values, cap, CapabilityPurpose::NewWork)),
        capabilities
            .iter()
            .all(|cap| axis(values, cap, CapabilityPurpose::SettleExisting)),
        capabilities
            .iter()
            .all(|cap| axis(values, cap, CapabilityPurpose::History)),
    )
}

fn procurement_actor(current: &AuthorizedWorkContext) -> ProcurementWorkActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    ProcurementWorkActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        permissions: current.command_iam_metadata().permissions.clone(),
        modules: current.modules().to_vec(),
        same_person_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
        expires_at: current.expires_at(),
    }
}

async fn procurement_purchasing(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
) -> Result<Option<ProcurementPurchasingAccess>, Error> {
    let mode =
        package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").map_err(PgTransactionError::Business)?;
    match mode {
        PackageEnforcementMode::Disabled => Ok(None),
        _ => {
            let workspace = current.selection().workspace();
            let axes = purchase_axes(
                connection,
                current.holding_id(),
                &workspace.company_id,
                &["supply.purchasing"],
                &[
                    CapabilityPurpose::NewWork,
                    CapabilityPurpose::SettleExisting,
                    CapabilityPurpose::History,
                ],
                mode,
                now,
            )
            .await?;
            let (new_work, settle_existing, history) = axes_of(&axes, "supply.purchasing");
            Ok(Some(ProcurementPurchasingAccess {
                new_work,
                settle_existing,
                history,
            }))
        }
    }
}

fn customer_access_actor(current: &AuthorizedWorkContext) -> AccessActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    AccessActor {
        user_id: current.user_id().clone(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.clone(),
        role: Some(assignment.role.clone()),
        authority_revision: Some(selected.revision()),
        assignment_version: Some(assignment.version),
        permissions: current.command_iam_metadata().permissions.clone(),
        expires_at: current.expires_at(),
    }
}

fn contains_release_version(scheduled: &str) -> bool {
    // Retained regex: release.software_version='release-[0-9a-f]{64}'
    let Some(start) = scheduled.find("software_version='release-") else {
        return false;
    };
    let rest = &scheduled[start + "software_version='release-".len()..];
    rest.len() >= 65
        && rest[..64].chars().all(|ch| ch.is_ascii_hexdigit())
        && rest[64..].starts_with('\'')
}

fn convert_legal_bundles(
    bundle: erpx_legal_server::public::legal_work::LegalWorkRows,
) -> LegalWorkRows {
    LegalWorkRows {
        records: bundle
            .records
            .into_iter()
            .map(|row| LegalWorkRow {
                id: row.id,
                title: row.title,
                kind: row.kind,
                state: row.state,
                owner_id: row.owner_id,
                updated_at: row.updated_at,
                purchase_can_act: row.purchase_can_act,
            })
            .collect(),
        tasks: bundle
            .tasks
            .into_iter()
            .map(|row| LegalAssignedTaskWorkRow {
                id: row.id,
                item_id: row.item_id,
                title: row.title,
                record_title: row.record_title,
                state: row.state,
                updated_at: row.updated_at,
                purchase_can_act: row.purchase_can_act,
            })
            .collect(),
        approvals: bundle
            .approvals
            .into_iter()
            .map(|row| LegalApprovalWorkRow {
                id: row.id,
                title: row.title,
                updated_at: row.updated_at,
                purchase_can_act: row.purchase_can_act,
            })
            .collect(),
    }
}

fn scope_kind(kind: WorkScopeKind) -> &'static str {
    match kind {
        WorkScopeKind::Holding => "holding",
        WorkScopeKind::Branch => "branch",
        WorkScopeKind::Department => "department",
    }
}

pub(crate) struct WorkSnapshotProbe {
    room_charge_pool: Option<erpx_platform_runtime_server::public::postgres::DatabasePool>,
    environment: crate::finance_journal_environment::FinanceJournalEnvironment,
}

impl WorkSnapshotProbe {
    pub(crate) fn new(
        pool: erpx_platform_runtime_server::public::postgres::DatabasePool,
        environment: crate::finance_journal_environment::FinanceJournalEnvironment,
    ) -> Self {
        Self {
            room_charge_pool: Some(pool),
            environment,
        }
    }
}

/// Fixed-instant clock for per-row reads that take a `Clock`: the
/// snapshot instant is the retained evaluation time for every source.
struct SnapshotClock(TimestampMillis);

impl erpx_platform_shared_server::public::Clock for SnapshotClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

/// Identity `pc_lifecycle_work_reviews` execution for the lifecycle
/// work port: pending IAM reviews for the Company on the caller's unit.
struct LifecycleReviews;

impl PeopleLifecycleReviewPort for LifecycleReviews {
    fn reviews<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        company_id: &'a str,
    ) -> erpx_people_payroll_server::public::people_lifecycle_work::PeopleLifecycleReviewFuture<
        'a,
        Vec<PeopleLifecycleReviewRow>,
    > {
        Box::pin(async move {
            let connection = unit.ok_or_else(|| -> Error {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "WORK_PROBE_UNAVAILABLE",
                    "The lifecycle reviews read requires the snapshot unit.",
                )
                .into()
            })?;
            let rows = sqlx::query(sqlx::AssertSqlSafe(renumber(
                erpx_identity_access_server::public::control_read_plan::SQL_LIFECYCLE_WORK_REVIEWS,
            )))
            .bind(company_id)
            .fetch_all(&mut *connection)
            .await?;
            let mut reviews = Vec::with_capacity(rows.len());
            for row in rows {
                reviews.push(PeopleLifecycleReviewRow {
                    id: row.try_get("id")?,
                    reason: row.try_get("reason")?,
                    created_at: row.try_get("created_at")?,
                });
            }
            Ok(reviews)
        })
    }
}

fn people_work_source_actor(current: &AuthorizedWorkContext) -> PeopleWorkSourceActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    PeopleWorkSourceActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        permissions: current.command_iam_metadata().permissions.clone(),
    }
}

fn people_package_mode() -> Result<PackageEnforcementMode, Error> {
    Ok(
        match people_package_enforcement_mode().map_err(PgTransactionError::Business)? {
            PeopleEnforcementMode::Disabled => PackageEnforcementMode::Disabled,
            PeopleEnforcementMode::Shadow => PackageEnforcementMode::Shadow,
            PeopleEnforcementMode::Enforced => PackageEnforcementMode::Enforced,
        },
    )
}

/// Composition `CommercePurchaseAccessPort`: per-capability axes from
/// the Commercial catalogue reader on the caller's connection.
struct CommercePurchasedAccessPortImpl {
    holding: HoldingId,
}

impl erpx_commerce_server::public::order_flow::CommercePurchaseAccessPort
    for CommercePurchasedAccessPortImpl
{
    fn purchased_accesses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        capabilities: &'a [&'a str],
        mode: CommerceEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, std::collections::BTreeMap<String, CommercePurchasedAccess>, BusinessError>
    {
        Box::pin(async move {
            let package_mode = match mode {
                CommerceEnforcementMode::Disabled => PackageEnforcementMode::Disabled,
                CommerceEnforcementMode::Shadow => PackageEnforcementMode::Shadow,
                CommerceEnforcementMode::Enforced => PackageEnforcementMode::Enforced,
            };
            let company_id = CompanyId::new(company.to_owned())?;
            let catalogue = current_package_catalogue()?;
            let mut reader = PgCompanyPurchaseReader::new(
                self.holding.clone(),
                company_id,
                connection,
                &catalogue,
            );
            let mut axes: Vec<(String, CapabilityPurpose, bool)> = Vec::new();
            let mut denials: std::collections::BTreeMap<
                String,
                Option<erpx_commerce_server::public::order_flow::CommerceHistoryDenial>,
            > = std::collections::BTreeMap::new();
            for purpose in [
                CapabilityPurpose::NewWork,
                CapabilityPurpose::SettleExisting,
                CapabilityPurpose::History,
            ] {
                let inspection = reader
                    .inspect(
                        &PurchaseRequest {
                            capabilities: capabilities
                                .iter()
                                .map(|cap| (*cap).to_owned())
                                .collect(),
                            purpose,
                            mode: package_mode,
                        },
                        now,
                    )
                    .await?;
                for access in &inspection.access {
                    axes.push((access.capability.clone(), purpose, access.allowed_by_mode));
                    if purpose == CapabilityPurpose::History {
                        let denial = if access.allowed_by_mode {
                            None
                        } else {
                            Some(match access.decision.code {
                                erpx_commercial_server::public::purchases::PackageDecisionCode::PackageDraining => {
                                    erpx_commerce_server::public::order_flow::CommerceHistoryDenial::PackageDraining
                                }
                                erpx_commercial_server::public::purchases::PackageDecisionCode::PackageInactive => {
                                    erpx_commerce_server::public::order_flow::CommerceHistoryDenial::PackageInactive
                                }
                                erpx_commercial_server::public::purchases::PackageDecisionCode::DependencyRequired => {
                                    erpx_commerce_server::public::order_flow::CommerceHistoryDenial::DependencyRequired
                                }
                                _ => {
                                    erpx_commerce_server::public::order_flow::CommerceHistoryDenial::PackageRequired
                                }
                            })
                        };
                        denials.insert(access.capability.clone(), denial);
                    }
                }
            }
            let mut map = std::collections::BTreeMap::new();
            for capability in capabilities {
                map.insert(
                    (*capability).to_owned(),
                    CommercePurchasedAccess {
                        new_work: axis(&axes, capability, CapabilityPurpose::NewWork),
                        settle_existing: axis(&axes, capability, CapabilityPurpose::SettleExisting),
                        history: axis(&axes, capability, CapabilityPurpose::History),
                        history_denial: denials.get(*capability).copied().flatten(),
                    },
                );
            }
            Ok(map)
        })
    }
}

/// RFQ write-staging purchase port over the same Commerce owner read.
#[cfg(feature = "private-field-api")]
pub(crate) fn commerce_purchased_access_port(
    holding: HoldingId,
) -> Arc<dyn erpx_commerce_server::public::order_flow::CommercePurchaseAccessPort> {
    Arc::new(CommercePurchasedAccessPortImpl { holding })
}

/// Order-flow purchase guard adapter over the Commerce owner read.
pub(crate) struct OrderFlowGuard {
    pub(crate) holding: HoldingId,
}

impl erpx_workflow_server::public::flow_resolution::CommerceFlowPurchaseGuard for OrderFlowGuard {
    fn order_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        Option<erpx_workflow_server::public::flow_resolution::PurchasedAccess>,
        BusinessError,
    > {
        Box::pin(async move {
            let commerce_actor = CommerceFlowActor {
                user_id: actor.user_id.clone(),
                assignment_id: actor.assignment_id.clone(),
                role: actor.role.clone(),
                company_id: actor.company_id.clone(),
                branch_id: actor.branch_id.clone(),
                department_id: actor.department_id.clone(),
                has_commerce_read: actor.has_commerce_read,
            };
            let facts = CommercePurchasedAccessPortImpl {
                holding: self.holding.clone(),
            };
            let access =
                require_order_flow_read(connection, &commerce_actor, id, now, &facts).await?;
            Ok(access.map(|access| {
                erpx_workflow_server::public::flow_resolution::PurchasedAccess {
                    new_work: access.new_work,
                    settle_existing: access.settle_existing,
                    history: access.history,
                }
            }))
        })
    }
}

/// Facts adapter: commerce inherent read mapped onto the workflow port.
pub(crate) struct OrderFlowFactsAdapter;

impl erpx_workflow_server::public::flow_resolution::CommerceOrderFlowFactsPort
    for OrderFlowFactsAdapter
{
    fn order_facts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        Option<erpx_workflow_server::public::flow_resolution::OrderFlowFacts>,
        BusinessError,
    > {
        Box::pin(async move {
            let facts = PgCommerceOrderFlowFacts
                .order_facts(connection, actor, id, now)
                .await?;
            Ok(facts.map(
                |facts| erpx_workflow_server::public::flow_resolution::OrderFlowFacts {
                    has_service_lines: facts.has_service_lines,
                    fulfillment_pending: facts.fulfillment_pending,
                    fulfillment_ready: facts.fulfillment_ready,
                    fulfillment_stock_gl: facts.fulfillment_stock_gl,
                },
            ))
        })
    }
}

// ---------------------------------------------------------------------------
// otherFlowWork composition binding adapters (R7T6W12 draft).
// Mirrors the OrderFlowGuard template above: project the workflow
// FlowResolutionActor onto the owner actor, call the owner read,
// map the purchased access 1:1 (None = enforcement disabled).

fn other_flow_purchased_access(
    new_work: bool,
    settle_existing: bool,
    history: bool,
) -> erpx_workflow_server::public::flow_resolution::PurchasedAccess {
    erpx_workflow_server::public::flow_resolution::PurchasedAccess {
        new_work,
        settle_existing,
        history,
    }
}

fn inventory_flow_actor(
    actor: &erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
) -> erpx_inventory_server::public::flow_purchase_guard::InventoryFlowActor {
    erpx_inventory_server::public::flow_purchase_guard::InventoryFlowActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        has_inventory_read: actor.has_inventory_read,
    }
}

/// Inventory purchase facts over the composition `purchase_axes`
/// helper (the CountPurchasedAccess pattern, kept local so this
/// binding needs no visibility change in inventory_count_reads).
pub(crate) struct OtherFlowInventoryPurchaseFacts {
    holding: HoldingId,
}

impl erpx_inventory_server::public::flow_purchase_guard::InventoryPurchaseAccessPort
    for OtherFlowInventoryPurchaseFacts
{
    fn purchased_accesses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        capabilities: &'a [&'a str],
        mode: erpx_inventory_server::public::flow_purchase_guard::InventoryEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        std::collections::BTreeMap<
            String,
            erpx_inventory_server::public::flow_purchase_guard::InventoryPurchasedAccess,
        >,
        BusinessError,
    > {
        Box::pin(async move {
            let company_id = CompanyId::new(company)?;
            let package_mode = match mode {
                erpx_inventory_server::public::flow_purchase_guard::InventoryEnforcementMode::Disabled => {
                    PackageEnforcementMode::Disabled
                }
                erpx_inventory_server::public::flow_purchase_guard::InventoryEnforcementMode::Shadow => {
                    PackageEnforcementMode::Shadow
                }
                erpx_inventory_server::public::flow_purchase_guard::InventoryEnforcementMode::Enforced => {
                    PackageEnforcementMode::Enforced
                }
            };
            let axes = purchase_axes(
                connection,
                &self.holding,
                &company_id,
                capabilities,
                &[
                    CapabilityPurpose::NewWork,
                    CapabilityPurpose::SettleExisting,
                    CapabilityPurpose::History,
                ],
                package_mode,
                now,
            )
            .await?;
            Ok(capabilities
                .iter()
                .map(|capability| {
                    (
                        (*capability).to_owned(),
                        erpx_inventory_server::public::flow_purchase_guard::InventoryPurchasedAccess {
                            new_work: axis(&axes, capability, CapabilityPurpose::NewWork),
                            settle_existing: axis(&axes, capability, CapabilityPurpose::SettleExisting),
                            history: axis(&axes, capability, CapabilityPurpose::History),
                        },
                    )
                })
                .collect())
        })
    }
}

/// Workflow marked-count authority bridge: the workflow trait takes
/// `FlowResolutionActor` + workflow `MarkedCountKind`, the inventory
/// owner port takes `InventoryFlowActor` + inventory kind. Variants
/// map 1:1; the delegate is the owner PG port.
pub(crate) struct OtherFlowMarkedAuthority;

impl erpx_workflow_server::public::flow_resolution::MarkedCountAuthorityPort
    for OtherFlowMarkedAuthority
{
    fn require_marked_authority<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        kind: erpx_workflow_server::public::flow_resolution::MarkedCountKind,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let kind = match kind {
                erpx_workflow_server::public::flow_resolution::MarkedCountKind::Service => {
                    erpx_inventory_server::public::marked_count_authority::MarkedCountKind::Service
                }
                erpx_workflow_server::public::flow_resolution::MarkedCountKind::Pos => {
                    erpx_inventory_server::public::marked_count_authority::MarkedCountKind::Pos
                }
                erpx_workflow_server::public::flow_resolution::MarkedCountKind::Manufacturing => {
                    erpx_inventory_server::public::marked_count_authority::MarkedCountKind::Manufacturing
                }
                erpx_workflow_server::public::flow_resolution::MarkedCountKind::Initial => {
                    erpx_inventory_server::public::marked_count_authority::MarkedCountKind::Initial
                }
            };
            let actor = inventory_flow_actor(actor);
            let port =
                erpx_inventory_server::public::marked_count_authority::PgMarkedCountAuthorityPort::new();
            <erpx_inventory_server::public::marked_count_authority::PgMarkedCountAuthorityPort as erpx_inventory_server::public::marked_count_authority::MarkedCountAuthorityPort>::require_marked_authority(&port, connection, &actor, kind, now).await
        })
    }
}

/// Inventory count/transfer purchase guard over the owner reads.
/// The workflow `authority` argument is not forwarded: the owner
/// count read consumes the inventory marked port directly, and the
/// bridge above delegates to that same port, so both paths converge.
pub(crate) struct OtherFlowInventoryGuard {
    pub(crate) holding: HoldingId,
}

impl erpx_workflow_server::public::flow_resolution::InventoryFlowPurchaseGuard
    for OtherFlowInventoryGuard
{
    fn count_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        id: &'a str,
        _authority: &'a dyn erpx_workflow_server::public::flow_resolution::MarkedCountAuthorityPort,
        now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        Option<erpx_workflow_server::public::flow_resolution::PurchasedAccess>,
        BusinessError,
    > {
        Box::pin(async move {
            let actor = inventory_flow_actor(actor);
            let facts = OtherFlowInventoryPurchaseFacts {
                holding: self.holding.clone(),
            };
            let authority =
                erpx_inventory_server::public::marked_count_authority::PgMarkedCountAuthorityPort::new();
            let access =
                erpx_inventory_server::public::flow_purchase_guard::require_count_flow_read(
                    connection, &actor, id, now, &facts, &authority,
                )
                .await?;
            Ok(access.map(|access| {
                other_flow_purchased_access(access.new_work, access.settle_existing, access.history)
            }))
        })
    }

    fn transfer_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        Option<erpx_workflow_server::public::flow_resolution::PurchasedAccess>,
        BusinessError,
    > {
        Box::pin(async move {
            let actor = inventory_flow_actor(actor);
            let facts = OtherFlowInventoryPurchaseFacts {
                holding: self.holding.clone(),
            };
            let access =
                erpx_inventory_server::public::flow_purchase_guard::require_transfer_flow_read(
                    connection, &actor, id, now, &facts,
                )
                .await?;
            Ok(access.map(|access| {
                other_flow_purchased_access(access.new_work, access.settle_existing, access.history)
            }))
        })
    }
}

fn workforce_flow_actor(
    actor: &erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
) -> erpx_people_payroll_server::public::leave_flow_guard::WorkforceFlowActor {
    erpx_people_payroll_server::public::leave_flow_guard::WorkforceFlowActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        has_leave_evidence_read: actor.has_leave_evidence_read,
        has_authority_context: actor.has_authority_context,
        session_id: actor.session_id.clone(),
        authority_revision: actor.authority_revision,
        assignment_version: actor.assignment_version,
        role_revision: actor.role_revision,
        identity_version: actor.identity_version,
        emergency_until: actor.emergency_until,
        hr_appointment_version: actor.hr_appointment_version,
    }
}

/// One workforce guard for both leave and payroll limbs (the
/// combined resolver shares one `W`). The payroll owner read is
/// actor-scoped: the trait record id is not bound.
#[derive(Clone)]
pub(crate) struct OtherFlowWorkforceGuard;

impl erpx_workflow_server::public::flow_resolution::WorkforceFlowPurchaseGuard
    for OtherFlowWorkforceGuard
{
    fn payroll_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        _id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        Option<erpx_workflow_server::public::flow_resolution::PurchasedAccess>,
        BusinessError,
    > {
        Box::pin(async move {
            let actor = workforce_flow_actor(actor);
            let access =
                erpx_people_payroll_server::public::leave_flow_guard::require_payroll_flow_access(
                    connection, &actor, now,
                )
                .await?;
            Ok(access.map(|access| {
                other_flow_purchased_access(access.new_work, access.settle_existing, access.history)
            }))
        })
    }

    fn leave_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        Option<erpx_workflow_server::public::flow_resolution::PurchasedAccess>,
        BusinessError,
    > {
        Box::pin(async move {
            let actor = workforce_flow_actor(actor);
            let access =
                erpx_people_payroll_server::public::leave_flow_guard::require_leave_flow_read(
                    connection, &actor, id, now,
                )
                .await?;
            Ok(access.map(|access| {
                other_flow_purchased_access(access.new_work, access.settle_existing, access.history)
            }))
        })
    }
}

/// Finance legacy-journal fence (company-bound only; `()` result).
pub(crate) struct OtherFlowJournalGuard;

impl erpx_workflow_server::public::flow_resolution::JournalFlowGuard for OtherFlowJournalGuard {
    fn journal_guard<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        id: &'a str,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::journal_flow_guard::require_journal_flow_read(
                connection,
                &actor.company_id,
                id,
            )
            .await
        })
    }
}

/// Finance legacy-invoice fence; a passed fence admits with `None`
/// (the landed port carries no purchase fact).
pub(crate) struct OtherFlowInvoiceGuard;

impl erpx_workflow_server::public::flow_resolution::InvoiceFlowGuard for OtherFlowInvoiceGuard {
    fn invoice_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        id: &'a str,
        _now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        Option<erpx_workflow_server::public::flow_resolution::PurchasedAccess>,
        BusinessError,
    > {
        Box::pin(async move {
            erpx_finance_server::public::invoice_flow::require_invoice_flow_read(
                connection,
                &actor.company_id,
                id,
            )
            .await?;
            Ok(None)
        })
    }
}

/// Invoice facts: records definitions request, finance posted-by,
/// people-payroll strict spending pools. All three owner reads are
/// company/actor-scoped exactly as the trait binds them.
pub(crate) struct OtherFlowInvoiceFacts;

impl erpx_workflow_server::public::flow_resolution::InvoiceFlowFactsPort for OtherFlowInvoiceFacts {
    fn invoice_request<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        source_id: Option<&'a str>,
        _now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        Option<erpx_workflow_server::public::flow_resolution::InvoiceRequestFact>,
        BusinessError,
    > {
        Box::pin(async move {
            let fact = erpx_records_server::public::flow_routing_request::read_definitions_request(
                connection,
                &actor.company_id,
                source_id,
            )
            .await?;
            Ok(fact.map(
                |fact| erpx_workflow_server::public::flow_resolution::InvoiceRequestFact {
                    requester_user_id: fact.requester_user_id,
                    created_by: fact.created_by,
                    approval_json: fact.approval_json,
                },
            ))
        })
    }

    fn invoice_journal_posted_by<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        journal_id: &'a str,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            erpx_finance_server::public::invoice_flow::read_workflow_journal_posted_by(
                connection,
                &actor.company_id,
                journal_id,
            )
            .await
        })
    }

    fn invoice_spending_users<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        role: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
        Box::pin(async move {
            erpx_people_payroll_server::public::spending_users::spending_user_ids(
                connection,
                &actor.company_id,
                branch_id,
                department_id,
                role,
                now,
            )
            .await
        })
    }
}

/// People-local route fact onto the workflow fact; the people
/// scope is dropped (the workflow fact carries none) and the
/// snapshot policy flag reduces to key presence, mirroring
/// `snapshot_has_department_policy` in the owner facts port.
fn other_flow_route_fact(
    route: erpx_people_payroll_server::public::expense_route::ExpenseRouteFact,
) -> erpx_workflow_server::public::flow_resolution::ExpenseRouteFact {
    erpx_workflow_server::public::flow_resolution::ExpenseRouteFact {
        steps: route
            .steps
            .into_iter()
            .map(
                |step| erpx_workflow_server::public::flow_resolution::ExpenseRouteStepFact {
                    user_id: step.user_id,
                    authority: step.authority,
                    candidate_user_ids: step.candidate_user_ids,
                    required_role: step.required_role,
                    stage: step.stage,
                    snapshot_department_policy: step
                        .snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.as_object())
                        .is_some_and(|object| object.contains_key("departmentPolicyVersion")),
                },
            )
            .collect(),
        blocked_reason: route.blocked_reason,
    }
}

/// Request facts over the people-payroll route ports. Purchase
/// route = modern `expense_route` at `SpendingKind::Purchase`;
/// department route = `legacy_expense_route(department_only)`.
/// Step candidates bridge the workflow bool policy flag back to a
/// snapshot carrying only the version key: the department/head
/// snapshot fields are not present on the workflow fact, so a
/// department-policy step revalidates through the person branch
/// and fails closed to no candidates (recorded parity delta; the
/// faithful fix is snapshot JSON on the workflow fact).
pub(crate) struct OtherFlowRequestFacts;

impl erpx_workflow_server::public::flow_resolution::RequestFlowFactsPort for OtherFlowRequestFacts {
    fn request_purchase_route<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        company: &'a str,
        owner: &'a str,
        excluded: &'a [&'a str],
        now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        erpx_workflow_server::public::flow_resolution::ExpenseRouteFact,
        BusinessError,
    > {
        Box::pin(async move {
            let excluded: Vec<String> = excluded.iter().map(|value| (*value).to_owned()).collect();
            let mut department =
                erpx_people_payroll_server::public::expense_ports::PgExpenseDepartmentPort;
            let route = erpx_people_payroll_server::public::expense_route::expense_route(
                connection,
                &mut department,
                erpx_people_payroll_server::public::expense_route::ExpenseRouteRequest {
                    company_id: company,
                    user_id: owner,
                    excluded: &excluded,
                    department_only: false,
                    kind: erpx_people_payroll_server::public::expense_route::SpendingKind::Purchase,
                    now,
                },
            )
            .await?;
            Ok(other_flow_route_fact(route))
        })
    }

    fn request_department_route<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        company: &'a str,
        owner: &'a str,
        excluded: &'a [&'a str],
        now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        erpx_workflow_server::public::flow_resolution::ExpenseRouteFact,
        BusinessError,
    > {
        Box::pin(async move {
            let excluded: Vec<String> = excluded.iter().map(|value| (*value).to_owned()).collect();
            let mut department =
                erpx_people_payroll_server::public::expense_ports::PgExpenseDepartmentPort;
            let route = erpx_people_payroll_server::public::expense_route::legacy_expense_route(
                connection,
                &mut department,
                company,
                owner,
                &excluded,
                true,
                now,
            )
            .await?;
            Ok(other_flow_route_fact(route))
        })
    }

    fn request_spending_step_candidates<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a erpx_workflow_server::public::flow_resolution::FlowResolutionActor,
        input: &'a erpx_workflow_server::public::flow_resolution::RequestSpendingStepInput<'a>,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
        Box::pin(async move {
            let scope = erpx_people_payroll_server::public::spending_users::SpendingScope {
                company_id: actor.company_id.clone(),
                branch_id: input.branch_id.map(str::to_owned),
                department_id: input.department_id.map(str::to_owned),
            };
            let step = input.step;
            let snapshot = if step.snapshot_department_policy {
                let mut object = serde_json::Map::new();
                object.insert(
                    "departmentPolicyVersion".to_owned(),
                    serde_json::Value::Bool(true),
                );
                Some(serde_json::Value::Object(object))
            } else {
                None
            };
            let saved = erpx_people_payroll_server::public::expense_route::SavedStepFact {
                stage: step.stage.clone(),
                required_role: step.required_role.clone(),
                candidate_user_ids: step.candidate_user_ids.clone(),
                snapshot,
            };
            let preparers: Vec<String> =
                input.preparers.iter().map(|value| (*value).to_owned()).collect();
            let decisions: Vec<String> =
                input.decisions.iter().map(|value| (*value).to_owned()).collect();
            let mut department =
                erpx_people_payroll_server::public::expense_ports::PgExpenseDepartmentPort;
            let mut identities =
                erpx_people_payroll_server::public::expense_ports::PgExpenseIdentityPort;
            erpx_people_payroll_server::public::expense_route::spending_step_candidates(
                connection,
                &mut department,
                &mut identities,
                erpx_people_payroll_server::public::expense_route::SpendingStepCandidatesRequest {
                    scope: &scope,
                    requester: input.owner,
                    preparers: &preparers,
                    step: &saved,
                    decisions: &decisions,
                    now: input.now,
                },
            )
            .await
        })
    }
}

/// Payroll read actor from the sealed selected context (mirrors
/// `people_payroll::payroll_actor`): Company is the authenticated
/// selection, never client-supplied.
fn other_flow_payroll_actor(
    current: &AuthorizedWorkContext,
) -> erpx_people_payroll_server::public::payroll_summary::PayrollReadActor {
    let workspace = current.selection().workspace();
    erpx_people_payroll_server::public::payroll_summary::PayrollReadActor {
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        permissions: current.command_iam_metadata().permissions.clone(),
        expires_at: current.expires_at(),
    }
}

/// Finance other-flow purchase access (non-reference invoice /
/// journal): disabled enforcement admits with `None`; otherwise
/// the `finance.accounting` history/settle axes gated by the
/// current-assignment scope verdict (the finance_expansion
/// pattern; retained `financeFlowAccess` binds finance.accounting).
async fn finance_other_flow_access(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
) -> Result<
    Option<erpx_finance_server::public::other_flow_work::FinanceOtherFlowPurchaseAccess>,
    PgTransactionError<BusinessError>,
> {
    let mode = crate::finance_supplier_batch::supplier_batch_purchase_mode()
        .map_err(PgTransactionError::Business)?;
    match mode {
        PackageEnforcementMode::Disabled => Ok(None),
        _ => {
            let workspace = current.selection().workspace();
            let axes = purchase_axes(
                connection,
                current.holding_id(),
                &workspace.company_id,
                &["finance.accounting"],
                &[
                    CapabilityPurpose::History,
                    CapabilityPurpose::SettleExisting,
                ],
                mode,
                now,
            )
            .await?;
            let in_scope = finance_current_scope(connection, current).await?;
            Ok(Some(
                erpx_finance_server::public::other_flow_work::FinanceOtherFlowPurchaseAccess {
                    history: in_scope
                        && axis(&axes, "finance.accounting", CapabilityPurpose::History),
                    settle_existing: in_scope
                        && axis(
                            &axes,
                            "finance.accounting",
                            CapabilityPurpose::SettleExisting,
                        ),
                },
            ))
        }
    }
}

pub(crate) fn flow_resolution_actor(
    current: &AuthorizedWorkContext,
) -> erpx_workflow_server::public::flow_resolution::FlowResolutionActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    erpx_workflow_server::public::flow_resolution::FlowResolutionActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        has_inventory_read: current.has_permission("inventory.read"),
        has_commerce_read: current.has_permission("commerce.read"),
        has_leave_evidence_read: current.has_permission("leave.evidence.read"),
        // The snapshot context always carries an admitted authority
        // (selected revision + assignment version); workforce-only
        // version fields stay unset (order resolution never reads them).
        has_authority_context: true,
        // Evaluated permission ids projected from the authorized
        // context (`iam.permissions ?? permissions` retained shape).
        permissions: Some(current.command_iam_metadata().permissions.clone()),
        display_name: None,
        session_id: Some(current.session_id().as_str().to_owned()),
        authority_revision: Some(selected.revision()),
        assignment_version: Some(assignment.version),
        role_revision: None,
        identity_version: None,
        emergency_until: None,
        hr_appointment_version: None,
    }
}

fn resolved_or_unavailable(
    facts: Vec<Option<EnrichedFlowFact>>,
    expected: usize,
) -> Result<Vec<OtherFlowResolved>, Error> {
    if facts.len() != expected {
        return unavailable();
    }
    let mut resolved = Vec::with_capacity(facts.len());
    for fact in facts {
        match fact {
            Some(fact) => resolved.push(OtherFlowResolved { fact }),
            None => return unavailable(),
        }
    }
    Ok(resolved)
}

impl DomainWorkProbe for WorkSnapshotProbe {
    fn other_flow_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
        kind: OtherFlowKind,
        reference: bool,
    ) -> PgWorkFuture<'a, Vec<OtherFlowWorkRow>, BusinessError> {
        Box::pin(async move {
            let workspace = current.selection().workspace();
            match kind {
                OtherFlowKind::Order => {
                    // Reference mode reuses the non-reference read:
                    // no native reference-order rows port exists
                    // (retained commerceWorkReferenceRows delta;
                    // the snapshot never requests reference rows).
                    let actor =
                        erpx_commerce_server::public::other_flow_work::CommerceOtherFlowWorkActor {
                            company_id: workspace.company_id.as_str().to_owned(),
                            branch_id: workspace
                                .branch_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                            department_id: workspace
                                .department_id
                                .as_ref()
                                .map(|id| id.as_str().to_owned()),
                            has_commerce_read: current.has_permission("commerce.read"),
                        };
                    let rows = erpx_commerce_server::public::other_flow_work::read_order_other_flow_work_rows_pg(
                        connection, &actor,
                    )
                    .await?;
                    Ok(rows
                        .into_iter()
                        .map(|row| OtherFlowWorkRow {
                            kind,
                            id: row.id,
                            title: row.title,
                            updated_at: row.updated_at,
                            archived_at: row.archived_at,
                            source_type: row.source_type,
                            created_by: row.created_by,
                        })
                        .collect())
                }
                OtherFlowKind::Invoice => {
                    let actor =
                        erpx_finance_server::public::other_flow_work::FinanceOtherFlowWorkActor {
                            company_id: workspace.company_id.as_str().to_owned(),
                            has_finance_read: current.has_permission("finance.read"),
                        };
                    let rows = if reference {
                        erpx_finance_server::public::other_flow_work::read_reference_invoice_other_flow_work_rows_pg(connection, &actor).await?
                    } else {
                        let access = finance_other_flow_access(connection, current, now).await?;
                        erpx_finance_server::public::other_flow_work::read_invoice_other_flow_work_rows_pg(
                            connection, &actor, access.as_ref(),
                        )
                        .await?
                    };
                    Ok(rows
                        .into_iter()
                        .map(|row| OtherFlowWorkRow {
                            kind,
                            id: row.id,
                            title: row.title,
                            updated_at: row.updated_at,
                            archived_at: row.archived_at,
                            source_type: row.source_type,
                            created_by: row.created_by,
                        })
                        .collect())
                }
                OtherFlowKind::Journal => {
                    let actor =
                        erpx_finance_server::public::other_flow_work::FinanceOtherFlowWorkActor {
                            company_id: workspace.company_id.as_str().to_owned(),
                            has_finance_read: current.has_permission("finance.read"),
                        };
                    let access = if reference {
                        None
                    } else {
                        finance_other_flow_access(connection, current, now).await?
                    };
                    let rows = erpx_finance_server::public::other_flow_work::read_journal_other_flow_work_rows_pg(
                        connection, &actor, access.as_ref(),
                    )
                    .await?;
                    Ok(rows
                        .into_iter()
                        .map(|row| OtherFlowWorkRow {
                            kind,
                            id: row.id,
                            title: row.title,
                            updated_at: row.updated_at,
                            archived_at: row.archived_at,
                            source_type: row.source_type,
                            created_by: row.created_by,
                        })
                        .collect())
                }
                OtherFlowKind::Payroll => {
                    let actor = other_flow_payroll_actor(current);
                    let rows = erpx_people_payroll_server::public::payroll_work_rows::read_payroll_other_flow_work_rows_pg(
                        connection, &actor, now,
                    )
                    .await?;
                    Ok(rows
                        .into_iter()
                        .map(|row| OtherFlowWorkRow {
                            kind,
                            id: row.id,
                            title: row.title,
                            updated_at: row.updated_at,
                            archived_at: row.archived_at,
                            source_type: row.source_type,
                            created_by: row.created_by,
                        })
                        .collect())
                }
            }
        })
    }

    fn other_flow_require_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        kind: OtherFlowKind,
        id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            match kind {
                OtherFlowKind::Payroll => {
                    // The trait carries no `now`; the owner access
                    // read takes the wall clock (selected-context
                    // expiry is rechecked inside against that time).
                    let now = TimestampMillis::new(
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|elapsed| elapsed.as_millis() as i64)
                            .unwrap_or(0),
                    );
                    let actor = other_flow_payroll_actor(current);
                    erpx_people_payroll_server::public::payroll_run::require_payroll_run_access_on(
                        connection, &actor, id, now,
                    )
                    .await?;
                    Ok(())
                }
                OtherFlowKind::Journal => {
                    let selected = current.selection();
                    let workspace = selected.workspace();
                    let assignment = selected.assignment();
                    let actor = erpx_finance_server::public::FinanceActor {
                        user_id: current.user_id().clone(),
                        holding_id: current.holding_id().clone(),
                        company_id: workspace.company_id.clone(),
                        assignment_id: assignment.id.clone(),
                    };
                    let id = RecordId::new(id.to_owned()).map_err(|_| {
                        BusinessError::new(
                            FailureKind::NotFound,
                            "FLOW_NOT_FOUND",
                            "The referenced record is unavailable in the current workspace.",
                        )
                    })?;
                    erpx_finance_server::public::journal_detail::read_journal_detail(
                        connection, &actor, &id,
                    )
                    .await?;
                    Ok(())
                }
                // No native single-record detail read is bound for
                // these kinds yet (order detail is repository-
                // generic; finance has no single-invoice detail
                // read). Reference mode stays loud instead of
                // fabricating access; the snapshot never requests
                // it (reference=false, the only native caller).
                OtherFlowKind::Order | OtherFlowKind::Invoice => {
                    Err(PgTransactionError::Business(BusinessError::new(
                        FailureKind::Unavailable,
                        "WORK_PROJECTION_SOURCE_UNBOUND",
                        "The Work Projection probe is not bound for this source.",
                    )))
                }
            }
        })
    }

    fn other_flow_facts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
        refs: &'a [(OtherFlowKind, String)],
    ) -> PgWorkFuture<'a, Vec<OtherFlowResolved>, BusinessError> {
        Box::pin(async move {
            let routing = erpx_workflow_server::public::flow_resolution::PgEnrichedFlowRouting::new(
                erpx_workflow_server::public::flow_resolution::PgCombinedFlowResolver::new(
                    erpx_workflow_server::public::flow_resolution::PgCombinedFlowResolvers {
                        inventory: erpx_workflow_server::public::flow_resolution::PgInventoryFlowResolver::with_authority(
                            OtherFlowInventoryGuard {
                                holding: current.holding_id().clone(),
                            },
                            OtherFlowMarkedAuthority,
                        ),
                        leave: erpx_workflow_server::public::flow_resolution::PgLeaveFlowResolver::new(
                            OtherFlowWorkforceGuard,
                        ),
                        journal: erpx_workflow_server::public::flow_resolution::PgJournalFlowResolver::new(
                            OtherFlowJournalGuard,
                        ),
                        order: erpx_workflow_server::public::flow_resolution::PgOrderFlowResolver::new(
                            OrderFlowGuard {
                                holding: current.holding_id().clone(),
                            },
                            OrderFlowFactsAdapter,
                        ),
                        invoice: erpx_workflow_server::public::flow_resolution::PgInvoiceFlowResolver::new(
                            OtherFlowInvoiceGuard,
                            OtherFlowInvoiceFacts,
                        ),
                        expense: erpx_workflow_server::public::flow_resolution::PgExpenseFlowResolver::new(
                            crate::expenses_flow::PgExpenseFlowGuardAdapter,
                            crate::expenses_flow::PgExpenseFlowFactsAdapter::new(),
                        ),
                        payroll: erpx_workflow_server::public::flow_resolution::PgPayrollFlowResolver::new(
                            OtherFlowWorkforceGuard,
                        ),
                        request: erpx_workflow_server::public::flow_resolution::PgRequestFlowResolver::new(
                            OtherFlowRequestFacts,
                        ),
                    },
                ),
            );
            let actor = flow_resolution_actor(current);
            let batch_refs: Vec<erpx_workflow_server::public::flow_resolution::FlowResolutionRef> =
                refs.iter()
                    .map(|(kind, id)| {
                        erpx_workflow_server::public::flow_resolution::FlowResolutionRef {
                            flow_kind: kind.as_str().to_owned(),
                            id: id.clone(),
                        }
                    })
                    .collect();
            let facts = routing
                .resolve_enriched_batch(connection, &actor, &batch_refs, now)
                .await?;
            resolved_or_unavailable(facts, refs.len())
        })
    }

    fn enriched_flow_facts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
        refs: &'a [(String, String)],
    ) -> PgWorkFuture<'a, Vec<Option<EnrichedFlowFact>>, BusinessError> {
        Box::pin(async move {
            let routing = erpx_workflow_server::public::flow_resolution::PgEnrichedFlowRouting::new(
                erpx_workflow_server::public::flow_resolution::PgCombinedFlowResolver::new(
                    erpx_workflow_server::public::flow_resolution::PgCombinedFlowResolvers {
                        inventory: erpx_workflow_server::public::flow_resolution::PgInventoryFlowResolver::with_authority(
                            OtherFlowInventoryGuard {
                                holding: current.holding_id().clone(),
                            },
                            OtherFlowMarkedAuthority,
                        ),
                        leave: erpx_workflow_server::public::flow_resolution::PgLeaveFlowResolver::new(
                            OtherFlowWorkforceGuard,
                        ),
                        journal: erpx_workflow_server::public::flow_resolution::PgJournalFlowResolver::new(
                            OtherFlowJournalGuard,
                        ),
                        order: erpx_workflow_server::public::flow_resolution::PgOrderFlowResolver::new(
                            OrderFlowGuard {
                                holding: current.holding_id().clone(),
                            },
                            OrderFlowFactsAdapter,
                        ),
                        invoice: erpx_workflow_server::public::flow_resolution::PgInvoiceFlowResolver::new(
                            OtherFlowInvoiceGuard,
                            OtherFlowInvoiceFacts,
                        ),
                        expense: erpx_workflow_server::public::flow_resolution::PgExpenseFlowResolver::new(
                            crate::expenses_flow::PgExpenseFlowGuardAdapter,
                            crate::expenses_flow::PgExpenseFlowFactsAdapter::new(),
                        ),
                        payroll: erpx_workflow_server::public::flow_resolution::PgPayrollFlowResolver::new(
                            OtherFlowWorkforceGuard,
                        ),
                        request: erpx_workflow_server::public::flow_resolution::PgRequestFlowResolver::new(
                            OtherFlowRequestFacts,
                        ),
                    },
                ),
            );
            let actor = flow_resolution_actor(current);
            let batch_refs: Vec<erpx_workflow_server::public::flow_resolution::FlowResolutionRef> =
                refs.iter()
                    .map(|(flow_kind, id)| {
                        erpx_workflow_server::public::flow_resolution::FlowResolutionRef {
                            flow_kind: flow_kind.clone(),
                            id: id.clone(),
                        }
                    })
                    .collect();
            routing
                .resolve_enriched_batch(connection, &actor, &batch_refs, now)
                .await
        })
    }

    fn support_ticket_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<TicketWorkItem>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let actor = TicketActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                permissions: TicketPermissions {
                    can_read: current.has_permission("support.read")
                        || current.has_permission("records.read"),
                    can_create: current.has_permission("support.create"),
                    can_write: current.has_permission("support.write"),
                    can_manage: current.has_permission("support.manage"),
                    can_work: current.has_permission("support.work"),
                },
                same_person_ids: current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
            };
            let mut ports = PgTicketPorts::new(
                connection,
                assignment.id.as_str().to_owned(),
                assignment.role.clone(),
                now.get(),
            );
            erpx_support_server::public::ticket::work(&mut ports, &actor)
                .await
                .map_err(PgTransactionError::Business)
        })
    }

    fn support_incident_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<IncidentWorkItem>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let actor = IncidentActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                permissions: IncidentPermissions {
                    can_read: current.has_permission("support.read")
                        || current.has_permission("records.read"),
                    can_work: current.has_permission("support.work"),
                    can_manage: current.has_permission("support.manage"),
                },
                same_person_ids: current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
            };
            let mut ports = PgIncidentPorts::new(
                connection,
                assignment.id.as_str().to_owned(),
                assignment.role.clone(),
                now.get(),
            );
            erpx_support_server::public::incident::work(&mut ports, &actor)
                .await
                .map_err(PgTransactionError::Business)
        })
    }

    fn support_session_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<erpx_support_server::public::session::SessionWorkItem>, BusinessError>
    {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let actor = SessionActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                permissions: SessionPermissions {
                    can_read: current.has_permission("support.read")
                        || current.has_permission("records.read"),
                    can_work: current.has_permission("support.work"),
                    can_manage: current.has_permission("support.manage"),
                },
                same_person_ids: current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
            };
            let scope = crate::support_ticket_read::support_scope(current);
            let snapshots =
                erpx_support_server::public::support_ticket_read::read_session_workspace_typed(
                    &mut *connection,
                    &scope,
                )
                .await?;
            let projections =
                erpx_support_server::public::session::project(&actor, &snapshots, now.get());
            Ok(erpx_support_server::public::session::work_items(
                &actor,
                &projections,
            ))
        })
    }

    fn refund_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, RefundWorkRows, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let actor = RefundWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                person_user_ids: current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                has_finance_read: current.has_permission("finance.read"),
                has_finance_approve: current.has_permission("finance.approve"),
                has_finance_pay: current.has_permission("finance.pay"),
            };
            let mode = crate::finance_supplier_batch::supplier_batch_purchase_mode()
                .map_err(PgTransactionError::Business)?;
            let capabilities = [
                "finance.banking",
                "finance.sales-posting",
                "finance.inventory-valuation",
            ];
            let (access, axes) = match mode {
                PackageEnforcementMode::Disabled => (None, Vec::new()),
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &capabilities,
                        &[
                            CapabilityPurpose::History,
                            CapabilityPurpose::SettleExisting,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let in_scope = finance_current_scope(connection, current).await?;
                    let any_history = in_scope
                        && capabilities
                            .iter()
                            .any(|cap| axis(&axes, cap, CapabilityPurpose::History));
                    (
                        Some(RefundWorkPurchaseAccess {
                            any_history,
                            enforced: mode == PackageEnforcementMode::Enforced,
                        }),
                        axes,
                    )
                }
            };
            let rows = read_refund_work_rows(connection, &actor, access.as_ref()).await?;
            if mode == PackageEnforcementMode::Disabled {
                return Ok(RefundWorkRows {
                    rows: rows.into_iter().map(|row| (row, None)).collect(),
                });
            }
            // Retained `requireFinanceDocumentHistory` selection for
            // kind=refund: base finance.banking when granted, else the
            // first granted foundation (sales-posting, then
            // inventory-valuation) whose document-history probe matches.
            // Other foundations probe FALSE for refunds and never select.
            let grants = purchase_grants(
                connection,
                current.holding_id(),
                &workspace.company_id,
                &capabilities,
                mode,
                now,
            )
            .await?;
            let granted = |cap: &str| {
                grants
                    .iter()
                    .find(|(name, _)| name == cap)
                    .is_some_and(|(_, allowed)| *allowed)
            };
            let mut paired = Vec::with_capacity(rows.len());
            for row in rows {
                let mut capability = "finance.banking";
                if !granted("finance.banking") {
                    if granted("finance.sales-posting")
                        && document_history_probe(
                            connection,
                            "finance_rd_document_history_refund_sales",
                            &row.id,
                            &actor.company_id,
                        )
                        .await?
                    {
                        capability = "finance.sales-posting";
                    } else if granted("finance.inventory-valuation")
                        && document_history_probe(
                            connection,
                            "finance_rd_document_history_refund_inventory",
                            &row.id,
                            &actor.company_id,
                        )
                        .await?
                    {
                        capability = "finance.inventory-valuation";
                    }
                }
                // Retained `checkPurchasedCapability` on the selected
                // capability: a mode refusal propagates fail-closed.
                if !axis(&axes, capability, CapabilityPurpose::History) {
                    let catalogue = current_package_catalogue()?;
                    let mut reader = PgCompanyPurchaseReader::new(
                        current.holding_id().clone(),
                        workspace.company_id.clone(),
                        connection,
                        &catalogue,
                    );
                    let inspection = reader
                        .inspect(
                            &PurchaseRequest {
                                capabilities: vec![capability.to_owned()],
                                purpose: CapabilityPurpose::History,
                                mode,
                            },
                            now,
                        )
                        .await?;
                    inspection.require_allowed()?;
                }
                let fact = RefundSourcePurchaseFact {
                    capability: capability.to_owned(),
                    settle_existing: axis(&axes, capability, CapabilityPurpose::SettleExisting),
                    history: axis(&axes, capability, CapabilityPurpose::History),
                };
                paired.push((row, Some(fact)));
            }
            Ok(RefundWorkRows { rows: paired })
        })
    }

    fn finance_expansion_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, FinanceExpansionWorkRows, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let actor = FinanceExpansionWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                scope_kind: scope_kind(assignment.scope_kind).to_owned(),
                person_user_ids: current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                has_finance_read: current.has_permission("finance.read"),
                has_finance_write: current.has_permission("finance.write"),
                has_finance_approve: current.has_permission("finance.approve"),
            };
            let mode = crate::finance_supplier_batch::supplier_batch_purchase_mode()
                .map_err(PgTransactionError::Business)?;
            let access = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let capabilities = [
                        "finance.accounting",
                        "finance.banking",
                        "finance.close",
                        "finance.advanced",
                        "finance.receivables",
                    ];
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &capabilities,
                        &[
                            CapabilityPurpose::History,
                            CapabilityPurpose::SettleExisting,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let in_scope = finance_current_scope(connection, current).await?;
                    let capability = |cap: &str| FinanceExpansionPurchaseCapability {
                        history: in_scope && axis(&axes, cap, CapabilityPurpose::History),
                        settle_existing: in_scope
                            && axis(&axes, cap, CapabilityPurpose::SettleExisting),
                    };
                    Some(FinanceExpansionWorkPurchaseAccess {
                        accounting: capability("finance.accounting"),
                        banking: capability("finance.banking"),
                        close: capability("finance.close"),
                        advanced: capability("finance.advanced"),
                        receivables: capability("finance.receivables"),
                        enforced: mode == PackageEnforcementMode::Enforced,
                    })
                }
            };
            let today = bangkok_today(now);
            let bundle =
                read_finance_expansion_work_bundle(connection, &actor, access.as_ref(), &today)
                    .await?;
            Ok(FinanceExpansionWorkRows { bundle, access })
        })
    }

    fn overtime_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<OvertimeWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let actor = OvertimeWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                assignment_id: assignment.id.as_str().to_owned(),
                role: assignment.role.clone(),
                permissions: current.command_iam_metadata().permissions.clone(),
            };
            let mode = people_package_enforcement_mode().map_err(PgTransactionError::Business)?;
            let purchase = match mode {
                PeopleEnforcementMode::Disabled => None,
                PeopleEnforcementMode::Shadow | PeopleEnforcementMode::Enforced => {
                    let package_mode = match mode {
                        PeopleEnforcementMode::Shadow => PackageEnforcementMode::Shadow,
                        _ => PackageEnforcementMode::Enforced,
                    };
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["people.workforce"],
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        package_mode,
                        now,
                    )
                    .await?;
                    Some(OvertimeWorkPurchase {
                        new_work: axis(&axes, "people.workforce", CapabilityPurpose::NewWork),
                        settle_existing: axis(
                            &axes,
                            "people.workforce",
                            CapabilityPurpose::SettleExisting,
                        ),
                        history: axis(&axes, "people.workforce", CapabilityPurpose::History),
                    })
                }
            };
            let rows = read_overtime_work_rows(
                connection,
                &actor,
                purchase.as_ref(),
                &mut erpx_people_payroll_server::public::overtime_approval::PgOvertimeApprovalFull::new(),
            )
            .await?;
            let actor_user_id = actor.user_id.clone();
            Ok(rows
                .iter()
                .map(|row| overtime_work_item(row, &actor_user_id))
                .map(|item| OvertimeWorkPresentationRow {
                    id: item.id,
                    kind: item.kind.to_owned(),
                    title: item.title.to_owned(),
                    detail: item.detail,
                    href: item.href,
                    status: item.status,
                    updated_at: item.updated_at,
                    queue: item.queue.as_str().to_owned(),
                    can_act: item.can_act,
                    next_action: item.next_action.map(str::to_owned),
                    responsible_queue: item.responsible_queue,
                    blocker: item.blocker,
                    relationships: item
                        .relationships
                        .iter()
                        .map(|value| (*value).to_owned())
                        .collect(),
                })
                .collect())
        })
    }

    fn talent_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<TalentWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let actor =
                crate::talent::talent_actor(current).map_err(PgTransactionError::Business)?;
            let workspace = current.selection().workspace();
            let mode = package_mode("ERPX_TALENT_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let purchase = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let capabilities = ["recruit.applications", "recruit.candidates"];
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &capabilities,
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    // Retained withTalentPurchasedRead history checks:
                    // a candidates denial hides the whole source.
                    if !axis(&axes, "recruit.candidates", CapabilityPurpose::History) {
                        return Ok(Vec::new());
                    }
                    let (new_work, settle_existing, history) =
                        axes_of(&axes, "recruit.applications");
                    Some(TalentApplicationsPurchase {
                        new_work,
                        settle_existing,
                        history,
                    })
                }
            };
            let rows = talent_work(&mut PgTalentWork::new(connection), &actor, now.get())
                .await
                .map_err(PgTransactionError::Business)?;
            let actor_user_id = actor.user_id.as_str().to_owned();
            Ok(talent_work_items(&rows, &actor_user_id, purchase.as_ref())
                .into_iter()
                .map(|item| TalentWorkPresentationRow {
                    id: item.id,
                    kind: item.kind.to_owned(),
                    title: item.title,
                    detail: item.detail,
                    href: item.href,
                    status: item.status,
                    updated_at: item.updated_at,
                    queue: item.queue.to_owned(),
                    can_act: item.can_act,
                    next_action: item.next_action.to_owned(),
                    responsible_queue: String::new(),
                    blocker: item.blocker.map(str::to_owned),
                    relationships: item
                        .relationships
                        .iter()
                        .map(|value| (*value).to_owned())
                        .collect(),
                })
                .collect())
        })
    }

    fn manufacturing_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<ManufacturingWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let actor =
                crate::manufacturing::bom_actor(current).map_err(PgTransactionError::Business)?;
            let workspace = current.selection().workspace();
            let mode = package_mode("ERPX_MANUFACTURING_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let rows = manufacturing_work(&mut PgManufacturingWork::new(connection), &actor, now)
                .await
                .map_err(PgTransactionError::Business)?;
            let purchases = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let capabilities = [
                        "manufacturing.bom",
                        "manufacturing.execution",
                        "planning.basic",
                        "planning.advanced-mrp",
                    ];
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &capabilities,
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let (new_work, settle_existing, history) =
                        axes_of(&axes, "manufacturing.execution");
                    let workspace_purchase = ManufacturingOrderPurchase {
                        new_work,
                        settle_existing,
                        history,
                    };
                    let mut records = std::collections::BTreeMap::new();
                    if workspace_purchase.history {
                        let branch_id = workspace
                            .branch_id
                            .as_ref()
                            .map(|id| id.as_str().to_owned());
                        let fetched = sqlx::query(sqlx::AssertSqlSafe(renumber(
                            PLAN_PURCHASE_WORKSPACE_RECORDS.sql,
                        )))
                        .bind(workspace.company_id.as_str())
                        .bind(branch_id.as_deref())
                        .bind(branch_id.as_deref())
                        .fetch_all(&mut *connection)
                        .await?;
                        for record in fetched {
                            let id: String = record.try_get("id")?;
                            let capability: String = record.try_get("capability")?;
                            let advanced: bool = record.try_get("advanced")?;
                            let mut caps = vec![capability.as_str()];
                            if advanced {
                                caps.push("planning.advanced-mrp");
                            }
                            let (new_work, settle_existing, history) = conjunction(&axes, &caps);
                            records.insert(
                                id,
                                ManufacturingOrderPurchase {
                                    new_work,
                                    settle_existing,
                                    history,
                                },
                            );
                        }
                    }
                    Some(ManufacturingWorkPurchases {
                        workspace: workspace_purchase,
                        records,
                    })
                }
            };
            Ok(manufacturing_work_items(&rows, purchases.as_ref())
                .into_iter()
                .map(|item| ManufacturingWorkPresentationRow {
                    id: item.id,
                    kind: item.kind.to_owned(),
                    title: item.title,
                    detail: item.detail,
                    href: item.href,
                    status: item.status,
                    updated_at: item.updated_at,
                    queue: item.queue.to_owned(),
                    can_act: item.can_act,
                    next_action: item.next_action.to_owned(),
                    responsible_queue: String::new(),
                    blocker: item.blocker.map(str::to_owned),
                    relationships: item
                        .relationships
                        .iter()
                        .map(|value| (*value).to_owned())
                        .collect(),
                })
                .collect())
        })
    }

    fn landed_cost_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<LandedCostWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let actor = LandedCostWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                person_user_ids: current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                has_finance_read: current.has_permission("finance.read"),
                has_finance_approve: current.has_permission("finance.approve"),
            };
            let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let access = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    // Retained current-assignment revalidation for
                    // finance.read: a stale assignment hides the source
                    // (the retained 403 skips this WP job).
                    if !finance_current_scope(connection, current).await? {
                        return Ok(Vec::new());
                    }
                    let capabilities = [
                        "supply.advanced-inventory",
                        "supply.receiving",
                        "supply.stock",
                    ];
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &capabilities,
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let (new_work, settle_existing, history) = conjunction(&axes, &capabilities);
                    Some(LandedCostSourceAccess {
                        new_work,
                        settle_existing,
                        history,
                    })
                }
            };
            let rows = read_landed_cost_work_rows(connection, &actor, access.as_ref()).await?;
            Ok(rows
                .iter()
                .map(|row| {
                    let item = landed_cost_work_item(row, &actor);
                    LandedCostWorkPresentationRow {
                        id: item.id,
                        kind: item.kind.to_owned(),
                        title: item.title,
                        detail: item.detail,
                        href: item.href,
                        status: item.status,
                        updated_at: item.updated_at,
                        queue: item.queue.as_str().to_owned(),
                        can_act: item.can_act,
                        action_kind: item.action_kind.as_str().to_owned(),
                        due_at: item.due_at,
                        responsible_queue: item.responsible_queue.to_owned(),
                        next_action: item.next_action.to_owned(),
                        relationships: item
                            .relationships
                            .iter()
                            .map(|value| (*value).to_owned())
                            .collect(),
                    }
                })
                .collect())
        })
    }

    fn pos_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, PosWorkRows, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let read_actor = erpx_pos_server::public::read::PosReadActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.clone(),
                branch_id: workspace.branch_id.clone(),
                department_id: workspace.department_id.clone(),
                permissions: current.command_iam_metadata().permissions.clone(),
                modules: current.modules().to_vec(),
                expires_at: current.expires_at(),
            };
            let mode = package_mode("ERPX_POS_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let purchase = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["pos.sales"],
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let (new_work, settle_existing, history) = axes_of(&axes, "pos.sales");
                    Some(PosSalesPurchase {
                        new_work,
                        settle_existing,
                        history,
                    })
                }
            };
            let rows = pos_work(&mut PgPosWork::new(connection), &read_actor, now)
                .await
                .map_err(PgTransactionError::Business)?;
            let transport_rows: Vec<PosWorkPresentationRow> =
                pos_work_items(&rows, purchase.as_ref())
                    .into_iter()
                    .map(|item| PosWorkPresentationRow {
                        id: item.id,
                        kind: item.kind.to_owned(),
                        category: item.category.to_owned(),
                        title: item.title,
                        detail: item.detail,
                        href: item.href,
                        status: item.status,
                        updated_at: item.updated_at,
                        queue: item.queue.to_owned(),
                        can_act: item.can_act,
                        relationships: item
                            .relationships
                            .iter()
                            .map(|value| (*value).to_owned())
                            .collect(),
                    })
                    .collect();
            // Room-charge-reversal append (stage "pos"), pool-backed per
            // the retained separation; the same settle drain applies.
            let mut room_charge_reversals = Vec::new();
            if let Some(pool) = self.room_charge_pool.clone() {
                let reader = PgRoomChargeReader::new(pool);
                let (enforced, history, settle_existing) = match &purchase {
                    None => (false, true, true),
                    Some(purchase) => (true, purchase.history, purchase.settle_existing),
                };
                let self_ids: Vec<String> = current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect();
                let query = RoomChargeQuery {
                    company: workspace.company_id.as_str().to_owned(),
                    branch: workspace
                        .branch_id
                        .as_ref()
                        .map(|id| id.as_str().to_owned()),
                    property: None,
                    actor: ActorDecision {
                        pos_approve: current.has_permission("pos.approve"),
                        pms_approve: current.has_permission("pms.approve"),
                        department: workspace.department_id.is_some(),
                        self_ids,
                    },
                    package: RoomChargePackageDecision {
                        enforced,
                        history,
                        settle_existing,
                    },
                };
                match read_room_charges(&reader, &query).await {
                    Ok(values) => {
                        for value in values {
                            if value.get("stage").and_then(serde_json::Value::as_str) != Some("pos")
                            {
                                continue;
                            }
                            let text = |key: &str| {
                                value
                                    .get(key)
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or_default()
                                    .to_owned()
                            };
                            let can_act = value
                                .get("canAct")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false);
                            room_charge_reversals.push(PosWorkPresentationRow {
                                id: text("id"),
                                kind: "pos".to_owned(),
                                category: "room-charge".to_owned(),
                                title: "Review Guest Account charge reversal".to_owned(),
                                detail: text("reason"),
                                href: "/pos?tab=history&queue=approval".to_owned(),
                                status: text("state"),
                                updated_at: value
                                    .get("updated_at")
                                    .and_then(serde_json::Value::as_i64)
                                    .unwrap_or(0),
                                queue: if can_act { "todo" } else { "waiting" }.to_owned(),
                                can_act,
                                relationships: vec!["approval".to_owned()],
                            });
                        }
                    }
                    // Owner refusals (no approve permission / department
                    // scope) append nothing, mirroring the retained read.
                    Err(error) if error.kind == FailureKind::Forbidden => {}
                    Err(error) => return Err(error.into()),
                }
            }
            Ok(PosWorkRows {
                rows: transport_rows,
                room_charge_reversals,
            })
        })
    }

    fn project_handoff_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<ProjectHandoffWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            // Retained current-work-authority witness: the selected
            // assignment must still be active for this user/role.
            let authority_row = sqlx::query(sqlx::AssertSqlSafe(renumber(
                SQL_PROJECT_CURRENT_WORK_AUTHORITY,
            )))
            .bind(assignment.id.as_str())
            .bind(workspace.company_id.as_str())
            .bind(current.user_id().as_str())
            .bind(assignment.role.as_str())
            .bind(now.get())
            .bind(now.get())
            .fetch_optional(&mut *connection)
            .await?;
            let mut same_person_ids: Vec<String> = current
                .command_iam_metadata()
                .person_user_ids
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect();
            let user_id = current.user_id().as_str().to_owned();
            if !same_person_ids.iter().any(|id| id == &user_id) {
                same_person_ids.push(user_id.clone());
            }
            let actor = ProjectHandoffWorkActor {
                user_id,
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                permissions: current.command_iam_metadata().permissions.clone(),
                modules: current.modules().to_vec(),
                current_authority: authority_row.is_some(),
                same_person: Arc::new(move |candidate: &str| {
                    same_person_ids.iter().any(|id| id == candidate)
                }),
            };
            let mode = package_mode("ERPX_PROJECTS_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let purchase = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["projects.handover"],
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let (new_work, settle_existing, history) = axes_of(&axes, "projects.handover");
                    Some(ProjectsHandoverPurchase {
                        new_work,
                        settle_existing,
                        history,
                    })
                }
            };
            let rows = project_handoff_work(
                &mut PgProjectHandoffWork::new(connection),
                &actor,
                purchase.as_ref(),
            )
            .await
            .map_err(PgTransactionError::Business)?;
            Ok(rows
                .iter()
                .map(|row| {
                    let presented = row.presentation(&actor);
                    ProjectHandoffWorkPresentationRow {
                        id: row.id.clone(),
                        kind: "project_handoff".to_owned(),
                        title: presented.title,
                        detail: presented.detail,
                        href: presented.href,
                        status: presented.status,
                        updated_at: presented.updated_at,
                        queue: row.purchase_queue(&actor, purchase.as_ref()).to_owned(),
                        can_act: row.purchase_can_act(&actor, purchase.as_ref()),
                        action_kind: "approval".to_owned(),
                        responsible_queue: presented.responsible_queue,
                        next_action: presented.next_action,
                        relationships: vec![presented.relationship.to_owned()],
                    }
                })
                .collect())
        })
    }

    fn pms_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, PmsWorkRows, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let actor = PmsWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                beta: current.beta(),
                assignment_id: Some(assignment.id.as_str().to_owned()),
                permissions: current.command_iam_metadata().permissions.clone(),
            };
            let mode = package_mode("ERPX_PMS_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let purchase = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["pms.front-desk"],
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let (new_work, settle_existing, history) = axes_of(&axes, "pms.front-desk");
                    Some(PmsFrontDeskPurchase {
                        new_work,
                        settle_existing,
                        history,
                    })
                }
            };
            let rows = pms_work(&mut PgPmsWork::new(connection), &actor)
                .await
                .map_err(PgTransactionError::Business)?;
            let transport_rows: Vec<PmsWorkPresentationRow> = rows
                .iter()
                .map(|row| {
                    let item = row.view(&actor);
                    PmsWorkPresentationRow {
                        id: item.id,
                        kind: item.kind,
                        title: item.title,
                        detail: item.detail,
                        href: item.href,
                        status: item.status,
                        updated_at: item.updated_at,
                        queue: item.queue.as_str().to_owned(),
                        can_act: item.can_act,
                        action_kind: item.action_kind,
                        responsible_queue: item.responsible_queue,
                        next_action: item.next_action,
                        blocker: item.blocker,
                        relationships: item.relationships,
                    }
                })
                .collect();
            // Room-charge-reversal append (stage "pms"), pool-backed;
            // WP applies the purchase overlay to both halves.
            let mut room_charge_reversals = Vec::new();
            if let Some(pool) = self.room_charge_pool.clone() {
                let reader = PgRoomChargeReader::new(pool);
                let (enforced, history, settle_existing) = match &purchase {
                    None => (false, true, true),
                    Some(purchase) => (true, purchase.history, purchase.settle_existing),
                };
                let self_ids: Vec<String> = current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect();
                let query = RoomChargeQuery {
                    company: workspace.company_id.as_str().to_owned(),
                    branch: workspace
                        .branch_id
                        .as_ref()
                        .map(|id| id.as_str().to_owned()),
                    property: None,
                    actor: ActorDecision {
                        pos_approve: current.has_permission("pos.approve"),
                        pms_approve: current.has_permission("pms.approve"),
                        department: workspace.department_id.is_some(),
                        self_ids,
                    },
                    package: RoomChargePackageDecision {
                        enforced,
                        history,
                        settle_existing,
                    },
                };
                match read_room_charges(&reader, &query).await {
                    Ok(values) => {
                        for value in values {
                            if value.get("stage").and_then(serde_json::Value::as_str) != Some("pms")
                            {
                                continue;
                            }
                            let text = |key: &str| {
                                value
                                    .get(key)
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or_default()
                                    .to_owned()
                            };
                            let can_act = value
                                .get("canAct")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false);
                            room_charge_reversals.push(PosWorkPresentationRow {
                                id: text("id"),
                                kind: "pms".to_owned(),
                                category: "room-charge".to_owned(),
                                title: "Review Guest Account charge reversal".to_owned(),
                                detail: text("reason"),
                                href: format!(
                                    "/pms/guest-accounts?property={}&queue=approval",
                                    text("property_id")
                                ),
                                status: text("state"),
                                updated_at: value
                                    .get("updated_at")
                                    .and_then(serde_json::Value::as_i64)
                                    .unwrap_or(0),
                                queue: if can_act { "todo" } else { "waiting" }.to_owned(),
                                can_act,
                                relationships: vec!["approval".to_owned()],
                            });
                        }
                    }
                    Err(error) if error.kind == FailureKind::Forbidden => {}
                    Err(error) => return Err(error.into()),
                }
            }
            Ok(PmsWorkRows {
                rows: transport_rows,
                room_charge_reversals,
                purchase: purchase.as_ref().map(|purchase| PmsWorkPurchaseTransport {
                    history: purchase.history,
                    settle_existing: purchase.settle_existing,
                }),
            })
        })
    }

    fn field_financial_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, FieldFinancialWorkRows, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let actor = FieldFinancialWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                has_finance_read: current.has_permission("finance.read"),
                has_module_finance_read: current.has_permission("module.finance.read"),
            };
            lock_field_financial_work_sources(connection).await?;
            let clock = SnapshotClock(now);
            let catalogue = current_package_catalogue().map_err(PgTransactionError::Business)?;
            let mode = crate::finance_supplier_batch::supplier_batch_purchase_mode()
                .map_err(PgTransactionError::Business)?;
            let presentation = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => Some(
                    crate::finance_presentation::read_finance_presentation(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &catalogue,
                        &clock,
                    )
                    .await?,
                ),
            };
            let access = match presentation.as_ref() {
                None => None,
                Some(presentation) => {
                    let values = presentation.values();
                    // Retained financeSourceAccess intersection: axes
                    // survive only under a current assignment scope.
                    let in_scope = finance_current_scope(connection, current).await?;
                    Some(FieldFinancialPurchaseAccess {
                        history: in_scope
                            && (values["finance.accounting"].history
                                || values["finance.service-invoice"].history),
                        can_post_invoice: presentation.can_post_invoice(),
                    })
                }
            };
            let config = crate::finance_journal_create::FinanceJournalCreateConfiguration::new(
                self.environment,
                current.holding_id().clone(),
                workspace.company_id.clone(),
                Arc::new(catalogue),
            )
            .map_err(PgTransactionError::Business)?;
            let candidates =
                read_field_financial_work_rows(connection, &actor, access.as_ref()).await?;
            let mut paired = Vec::with_capacity(candidates.len());
            for candidate in candidates {
                let result: Result<Option<(serde_json::Value, serde_json::Value)>, Error> =
                    async {
                        match candidate.kind {
                            FieldFinancialKind::Invoice => {
                                let context =
                                    crate::field_service_source_record::SourceRecordContext {
                                        purchase_locks: None,
                                        actor: current,
                                        holding: &config.holding,
                                        company: &config.company,
                                        catalogue: &config.catalogue,
                                        clock: &clock,
                                    };
                                let source = crate::finance_service_invoice_history::read_service_invoice_history(
                                    connection,
                                    &context,
                                    &candidate.id,
                                )
                                .await?;
                                let record = serde_json::to_value(&source.data().invoice)
                                    .map_err(|_| {
                                        PgTransactionError::Business(BusinessError::invalid(
                                            "FINANCE_WORK_INVALID",
                                            "Invalid financial source.",
                                        ))
                                    })?;
                                let settle =
                                    access.as_ref().is_none_or(|a| a.can_post_invoice);
                                let flow = crate::finance_service_invoice_flow::read_service_invoice_flow(
                                    connection,
                                    current,
                                    &record,
                                    settle,
                                    &clock,
                                )
                                .await?;
                                let view = flow.view.clone();
                                source.require_current(connection, &context).await?;
                                flow.require_current(
                                    connection,
                                    current,
                                    &record,
                                    settle,
                                    &clock,
                                )
                                .await?;
                                Ok(Some((record, view)))
                            }
                            FieldFinancialKind::Journal => {
                                let source = crate::finance_field_journal_flow::read_field_journal_flow(
                                    connection,
                                    current,
                                    &RecordId::new(&candidate.id)?,
                                    &config,
                                    &clock,
                                )
                                .await?;
                                let record = serde_json::to_value(source.workspace()?.journal)
                                    .map_err(|_| {
                                        PgTransactionError::Business(BusinessError::invalid(
                                            "FINANCE_WORK_INVALID",
                                            "Invalid financial source.",
                                        ))
                                    })?;
                                let view = source.view.clone();
                                source
                                    .require_current(connection, current, &config, &clock)
                                    .await?;
                                Ok(Some((record, view)))
                            }
                        }
                    }
                    .await;
                match result {
                    Ok(Some((record, flow))) => paired.push((candidate, record, flow)),
                    Ok(None) => {}
                    Err(PgTransactionError::Business(error))
                        if matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound) => {
                    }
                    Err(error) => return Err(error),
                }
            }
            Ok(FieldFinancialWorkRows { rows: paired })
        })
    }

    fn crm_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<CrmWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let person_user_ids: Vec<String> = current
                .command_iam_metadata()
                .person_user_ids
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect();
            let actor = erpx_crm_server::public::activity_workspace::ActivityActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                can_sales: current.has_permission("commerce.sales"),
                can_manage: current.has_permission("commerce.manage"),
                has_read: current.has_permission("commerce.read"),
                same_person_ids: person_user_ids.clone(),
            };
            let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let purchase = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["sales.crm"],
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let (new_work, settle_existing, history) = axes_of(&axes, "sales.crm");
                    Some(CrmSalesPurchase {
                        new_work,
                        settle_existing,
                        history,
                    })
                }
            };
            let entries = crm_work(&mut PgCrmWork::new(connection), &actor, purchase.as_ref())
                .await
                .map_err(PgTransactionError::Business)?;
            // Enforced filter stage (retained filterCRMPurchasedWork):
            // execute the analytics work-filter plan variant selected by
            // the actor's sales/read/pms permissions and rewrite entries.
            let entries = match mode {
                PackageEnforcementMode::Enforced if !entries.is_empty() => {
                    let sales = current.has_permission("commerce.sales");
                    let read = current.has_permission("commerce.read");
                    let pms = current.has_permission("pms.read");
                    let kind = match (sales, read, pms) {
                        (true, true, true) => "crm_rd_analytics_work_filter",
                        (true, true, false) => "crm_rd_analytics_work_filter_pms_denied",
                        (true, false, true) => "crm_rd_analytics_work_filter_read_denied",
                        (true, false, false) => {
                            "crm_rd_analytics_work_filter_read_denied_pms_denied"
                        }
                        (false, true, true) => "crm_rd_analytics_work_filter_sales_denied",
                        (false, true, false) => {
                            "crm_rd_analytics_work_filter_sales_denied_pms_denied"
                        }
                        (false, false, true) => {
                            "crm_rd_analytics_work_filter_sales_denied_read_denied"
                        }
                        (false, false, false) => {
                            "crm_rd_analytics_work_filter_sales_denied_read_denied_pms_denied"
                        }
                    };
                    let statement = crm_read_statement(kind)
                        .ok_or_else(|| -> Error { unavailable::<()>().unwrap_err() })?;
                    let mut ids: Vec<String> = Vec::new();
                    for entry in &entries {
                        if !ids.iter().any(|id| id == &entry.id) {
                            ids.push(entry.id.clone());
                        }
                    }
                    let branch = workspace
                        .branch_id
                        .as_ref()
                        .map(|id| id.as_str().to_owned());
                    let department = workspace
                        .department_id
                        .as_ref()
                        .map(|id| id.as_str().to_owned());
                    let assignment = selected.assignment();
                    let user_id = current.user_id().as_str();
                    let scope_args: Vec<Option<String>> = vec![
                        branch.clone(),
                        branch.clone(),
                        department.clone(),
                        department.clone(),
                        branch.clone(),
                        Some(user_id.to_owned()),
                        branch.clone(),
                        department.clone(),
                        department.clone(),
                        branch.clone(),
                        department.clone(),
                        Some(assignment.id.as_str().to_owned()),
                        Some(user_id.to_owned()),
                        Some(assignment.role.as_str().to_owned()),
                        branch.clone(),
                        branch.clone(),
                        Some(assignment.id.as_str().to_owned()),
                        Some(user_id.to_owned()),
                        Some(assignment.role.as_str().to_owned()),
                    ];
                    let mut query = sqlx::query(sqlx::AssertSqlSafe(renumber(statement.sql)))
                        .bind(assignment.id.as_str())
                        .bind(user_id)
                        .bind(assignment.role.as_str())
                        .bind(user_id)
                        .bind(user_id)
                        .bind(workspace.company_id.as_str())
                        .bind(ids.join(","));
                    for arg in &scope_args {
                        query = query.bind(arg.as_deref());
                    }
                    let fetched = query.fetch_all(&mut *connection).await?;
                    let mut visible = std::collections::BTreeMap::new();
                    for row in fetched {
                        let id: String = row.try_get("id")?;
                        let row_kind: String = row.try_get("kind")?;
                        let can_act: bool = row.try_get("can_act")?;
                        visible.insert((row_kind, id), can_act);
                    }
                    let settle_existing = purchase
                        .as_ref()
                        .is_some_and(|purchase| purchase.settle_existing);
                    filter_crm_work_entries(entries, &visible, settle_existing)
                }
                _ => entries,
            };
            Ok(entries
                .into_iter()
                .map(|entry| CrmWorkPresentationRow {
                    id: entry.id,
                    kind: entry.kind.to_owned(),
                    title: entry.title,
                    detail: entry.detail,
                    href: entry.href,
                    status: entry.status,
                    updated_at: entry.updated_at,
                    queue: entry.queue.to_owned(),
                    can_act: entry.can_act,
                    action_kind: entry.action_kind.map(str::to_owned),
                    responsible_queue: entry.responsible_queue,
                    next_action: entry.next_action,
                    due_at: entry.due_at,
                    blocker: entry.blocker,
                    relationships: entry
                        .relationships
                        .iter()
                        .map(|value| (*value).to_owned())
                        .collect(),
                })
                .collect())
        })
    }

    fn customer_followup_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<CustomerFollowupWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let actor = FollowupActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                assignment_id: assignment.id.as_str().to_owned(),
                role: assignment.role.clone(),
                session_id: Some(current.session_id().as_str().to_owned()),
                assignment_version: Some(assignment.version),
                permissions: current.command_iam_metadata().permissions.clone(),
            };
            let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let items = customer_followup_work(
                &mut PgCustomerFollowupWork::new(connection, mode),
                &actor,
                mode,
                now,
            )
            .await
            .map_err(PgTransactionError::Business)?;
            Ok(items
                .into_iter()
                .map(|item| {
                    let presented = item.presentation;
                    CustomerFollowupWorkPresentationRow {
                        id: presented.id,
                        kind: presented.work_type.to_owned(),
                        title: presented.title,
                        detail: presented.detail,
                        href: presented.href,
                        status: presented.status,
                        updated_at: presented.updated_at,
                        queue: presented.queue.to_owned(),
                        can_act: presented.can_act,
                        action_kind: presented.action_kind.map(str::to_owned),
                        responsible_queue: presented.responsible_queue,
                        next_action: presented.next_action,
                        due_at: presented.due_at,
                        blocker: presented.blocker.map(str::to_owned),
                        relationships: presented
                            .relationships
                            .iter()
                            .map(|value| (*value).to_owned())
                            .collect(),
                    }
                })
                .collect())
        })
    }

    fn transit_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<TransitWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let actor = TransitWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                person_user_ids: current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                has_inventory_read: current.has_permission("inventory.read"),
                has_inventory_prepare: current.has_permission("inventory.prepare"),
                has_finance_approve: current.has_permission("finance.approve"),
            };
            let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let access = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let capabilities = ["supply.transfers", "finance.inventory-valuation"];
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &capabilities,
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let (new_work, settle_existing, history) = axes_of(&axes, "supply.transfers");
                    Some(TransitSourceAccess {
                        new_work,
                        settle_existing,
                        loss_settle_existing: settle_existing
                            && axis(
                                &axes,
                                "finance.inventory-valuation",
                                CapabilityPurpose::SettleExisting,
                            ),
                        history,
                    })
                }
            };
            let rows = read_transit_work_rows(connection, &actor, access.as_ref()).await?;
            Ok(rows
                .iter()
                .map(|row| {
                    let item = transit_work_item(row, &actor);
                    TransitWorkPresentationRow {
                        id: item.id,
                        kind: item.kind.to_owned(),
                        title: item.title,
                        detail: item.detail,
                        href: item.href,
                        status: item.status,
                        updated_at: item.updated_at,
                        queue: item.queue.as_str().to_owned(),
                        can_act: item.can_act,
                        due_at: item.due_at,
                        responsible_queue: item.responsible_queue.to_owned(),
                        next_action: item.next_action.to_owned(),
                        blocker: item.blocker,
                        relationships: item
                            .relationships
                            .iter()
                            .map(|value| (*value).to_owned())
                            .collect(),
                    }
                })
                .collect())
        })
    }

    fn support_alert_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, SupportAlertWorkRows, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let mode = package_mode("ERPX_SUPPORT_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let (settle_existing, history) = match mode {
                PackageEnforcementMode::Disabled => (None, true),
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["support.sla"],
                        &[
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    (
                        Some(axis(
                            &axes,
                            "support.sla",
                            CapabilityPurpose::SettleExisting,
                        )),
                        axis(&axes, "support.sla", CapabilityPurpose::History),
                    )
                }
            };
            if !history {
                return Ok(SupportAlertWorkRows {
                    rows: Vec::new(),
                    settle_existing,
                });
            }
            let scope = SlaAlertWorkScope {
                company_id: workspace.company_id.as_str().to_owned(),
                user_id: current.user_id().as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                support_read: current.has_permission("support.read"),
                settle_existing,
            };
            let loaded = load_sla_alert_work(connection, scope)
                .await
                .map_err(PgTransactionError::Business)?;
            Ok(SupportAlertWorkRows {
                rows: loaded
                    .rows
                    .into_iter()
                    .map(|row| WpSupportAlertWorkRow {
                        id: row.id,
                        title: row.title,
                        breached_at: row.breached_at,
                        detected_at: row.detected_at,
                        acknowledged_by: row.acknowledged_by,
                        acknowledged_at: row.acknowledged_at,
                        can_ack: row.can_ack,
                        recipients: row.recipients,
                    })
                    .collect(),
                settle_existing: loaded.settle_existing,
            })
        })
    }

    fn support_policy_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        Vec<erpx_support_server::public::sla_policy_read::SlaPolicyWorkItem>,
        BusinessError,
    > {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let mode = package_mode("ERPX_SUPPORT_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let new_work = match mode {
                PackageEnforcementMode::Disabled => true,
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["support.sla"],
                        &[CapabilityPurpose::NewWork],
                        mode,
                        now,
                    )
                    .await?;
                    axis(&axes, "support.sla", CapabilityPurpose::NewWork)
                }
            };
            let scope = SlaPolicyReadScope {
                company_id: workspace.company_id.as_str().to_owned(),
                user_id: current.user_id().as_str().to_owned(),
                support_manage: current.has_permission("support.manage"),
                support_read: current.has_permission("support.read"),
                new_work,
            };
            let mut ports = PgSlaPolicyRead::new(connection, scope.clone());
            read_policy_work(&mut ports, &scope)
                .await
                .map_err(PgTransactionError::Business)
        })
    }

    fn rfq_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<RfqWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let actor = procurement_actor(current);
            let purchase = procurement_purchasing(connection, current, now).await?;
            let rows = rfq_work(&mut PgProcurementWork::new(connection), &actor, now)
                .await
                .map_err(PgTransactionError::Business)?;
            Ok(rfq_work_items(&rows, &actor, purchase.as_ref())
                .into_iter()
                .map(|item| RfqWorkPresentationRow {
                    id: item.id,
                    kind: item.item_type,
                    title: item.title,
                    detail: item.detail,
                    href: item.href,
                    status: item.status,
                    updated_at: item.updated_at,
                    queue: item.queue,
                    can_act: item.can_act,
                    action_kind: item.action_kind,
                    due_at: item.due_at,
                    responsible_queue: item.responsible_queue,
                    next_action: item.next_action,
                    blocker: item.blocker,
                    relationships: vec![item.relationship],
                })
                .collect())
        })
    }

    fn supplier_promise_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<SupplierPromiseWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let actor = procurement_actor(current);
            let purchase = procurement_purchasing(connection, current, now).await?;
            let rows = supplier_promise_work(&mut PgProcurementWork::new(connection), &actor, now)
                .await
                .map_err(PgTransactionError::Business)?;
            Ok(
                supplier_promise_work_items(&rows, &actor, purchase.as_ref())
                    .into_iter()
                    .map(|item| SupplierPromiseWorkPresentationRow {
                        id: item.id,
                        kind: item.item_type,
                        title: item.title,
                        detail: item.detail,
                        href: item.href,
                        status: item.status,
                        updated_at: item.updated_at,
                        queue: item.queue,
                        can_act: item.can_act,
                        due_at: item.due_at,
                        responsible_queue: item.responsible_queue,
                        next_action: item.next_action,
                        blocker: item.blocker,
                        relationships: vec![item.relationship],
                    })
                    .collect(),
            )
        })
    }

    fn supplier_batch_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<SupplierBatchWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let actor = SupplierBatchWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                person_user_ids: current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                has_finance_read: current.has_permission("finance.read"),
                has_finance_write: current.has_permission("finance.write"),
                has_finance_approve: current.has_permission("finance.approve"),
                has_finance_pay: current.has_permission("finance.pay"),
            };
            let mode = crate::finance_supplier_batch::supplier_batch_purchase_mode()
                .map_err(PgTransactionError::Business)?;
            let (purchase, source_only) = match mode {
                PackageEnforcementMode::Disabled => (None, false),
                _ => {
                    let capabilities = ["finance.banking", "finance.inventory-valuation"];
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &capabilities,
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let in_scope = finance_current_scope(connection, current).await?;
                    let scoped = |cap: &str, purpose: CapabilityPurpose| {
                        in_scope && axis(&axes, cap, purpose)
                    };
                    let purchase = SupplierBatchPurchaseAccess {
                        new_work: scoped("finance.banking", CapabilityPurpose::NewWork)
                            || scoped("finance.inventory-valuation", CapabilityPurpose::NewWork),
                        settle_existing: scoped(
                            "finance.banking",
                            CapabilityPurpose::SettleExisting,
                        ) || scoped(
                            "finance.inventory-valuation",
                            CapabilityPurpose::SettleExisting,
                        ),
                        history: scoped("finance.banking", CapabilityPurpose::History)
                            || scoped("finance.inventory-valuation", CapabilityPurpose::History),
                    };
                    let source_only = !scoped("finance.banking", CapabilityPurpose::History);
                    (Some(purchase), source_only)
                }
            };
            let rows =
                read_supplier_batch_work_rows(connection, &actor, purchase.as_ref(), source_only)
                    .await?;
            Ok(supplier_batch_work_items(&rows, &actor, purchase.as_ref())
                .into_iter()
                .map(|item| SupplierBatchWorkPresentationRow {
                    id: item.id,
                    kind: item.kind.to_owned(),
                    title: item.title.to_owned(),
                    detail: item.detail,
                    href: item.href,
                    status: item.status,
                    updated_at: item.updated_at,
                    queue: item.queue.to_owned(),
                    can_act: item.can_act,
                    action_kind: item.action_kind.to_owned(),
                    responsible_queue: item.responsible_queue.to_owned(),
                    next_action: item.next_action.to_owned(),
                    relationships: item
                        .relationships
                        .iter()
                        .map(|value| (*value).to_owned())
                        .collect(),
                })
                .collect())
        })
    }

    fn learning_assignment_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<AssignmentRow>, BusinessError> {
        Box::pin(async move {
            let actor = crate::learning::learning_actor(current)?;
            let mut repository =
                erpx_learning_server::public::learning::PgLearning::new(connection);
            repository.assignments(&actor, false).await
        })
    }

    fn field_service_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<FieldServiceWorkItem>, BusinessError> {
        Box::pin(async move {
            let workspace = current.selection().workspace();
            let catalogue =
                Arc::new(current_package_catalogue().map_err(PgTransactionError::Business)?);
            let clock = SnapshotClock(now);
            let prepared = match crate::field_service_workspace::prepare_workspace(
                connection,
                current,
                current.holding_id(),
                &workspace.company_id,
                &catalogue,
                &clock,
            )
            .await
            {
                // Work omits unpurchased sources (retained HTTP parity):
                // only this owner purchase denial becomes empty.
                Err(PgTransactionError::Business(error))
                    if error.kind == FailureKind::Forbidden && error.code == "PACKAGE_REQUIRED" =>
                {
                    return Ok(Vec::new());
                }
                other => other?,
            };
            let data = &prepared.reply.data;
            let aliases: Vec<String> = current
                .command_iam_metadata()
                .person_user_ids
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect();
            let items = erpx_field_service_server::public::work::field_service_work_items(
                &data.agreements,
                &data.orders,
                current.user_id().as_str(),
                &aliases,
                erpx_field_service_server::public::work::WorkRights {
                    can_write: data.can_write,
                    can_review: current.has_permission("records.review"),
                    can_parts: data.can_use_parts,
                    settle: prepared.rights.order_settle(),
                },
            )
            .ok_or_else(|| -> Error {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "WORK_PROJECTION_SOURCE_UNBOUND",
                    "The Work Projection probe is not bound for this source.",
                )
                .into()
            })?;
            prepared
                .require_current(
                    connection,
                    current,
                    current.holding_id(),
                    &workspace.company_id,
                    &catalogue,
                    &clock,
                )
                .await?;
            Ok(items)
        })
    }

    fn retirement_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<RetirementWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let _ = now;
            let selected = current.selection();
            let workspace = selected.workspace();
            let actor = RetirementWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                permissions: current.command_iam_metadata().permissions.clone(),
            };
            let items = read_retirement_work_items(connection, &actor).await?;
            let mode = people_package_mode()?;
            let visible = match mode {
                PackageEnforcementMode::Enforced => {
                    let ids: Vec<String> = {
                        let mut ids: Vec<String> = Vec::new();
                        for item in &items {
                            if !ids.iter().any(|id| id == &item.id) {
                                ids.push(item.id.clone());
                            }
                        }
                        ids
                    };
                    let source_actor = people_work_source_actor(current);
                    let facts =
                        people_work_source_access(connection, &source_actor, &ids, mode).await?;
                    facts.map(|facts| {
                        facts
                            .into_iter()
                            .map(|(id, fact)| (id, fact.to_retirement()))
                            .collect::<std::collections::BTreeMap<_, _>>()
                    })
                }
                _ => None,
            };
            let items = filter_retirement_work_items(items, visible.as_ref());
            Ok(items
                .into_iter()
                .map(|item| RetirementWorkPresentationRow {
                    id: item.id,
                    kind: item.kind.to_owned(),
                    title: item.title,
                    detail: item.detail,
                    href: item.href,
                    status: item.status,
                    updated_at: item.updated_at,
                    queue: item.queue.to_owned(),
                    can_act: item.can_act,
                    action_kind: item.action_kind.map(str::to_owned),
                    responsible_queue: item.responsible_queue,
                    next_action: item.next_action,
                    due_at: item.due_at,
                    relationships: item
                        .relationships
                        .iter()
                        .map(|value| (*value).to_owned())
                        .collect(),
                })
                .collect())
        })
    }

    fn people_lifecycle_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<PeopleLifecycleWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            let _ = now;
            let selected = current.selection();
            let workspace = selected.workspace();
            let actor = PeopleLifecycleWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                permissions: current.command_iam_metadata().permissions.clone(),
            };
            let mut reviews = LifecycleReviews;
            let items = read_people_lifecycle_work_items(connection, &actor, &mut reviews).await?;
            let mode = people_package_mode()?;
            let visible = match mode {
                PackageEnforcementMode::Enforced => {
                    let ids: Vec<String> = {
                        let mut ids: Vec<String> = Vec::new();
                        for item in &items {
                            if !ids.iter().any(|id| id == &item.id) {
                                ids.push(item.id.clone());
                            }
                        }
                        ids
                    };
                    let source_actor = people_work_source_actor(current);
                    let facts =
                        people_work_source_access(connection, &source_actor, &ids, mode).await?;
                    facts.map(|facts| {
                        facts
                            .into_iter()
                            .map(|(id, fact)| (id, fact.to_lifecycle()))
                            .collect::<std::collections::BTreeMap<_, _>>()
                    })
                }
                _ => None,
            };
            let items = filter_people_lifecycle_items(items, visible.as_ref());
            Ok(items
                .into_iter()
                .map(|item| PeopleLifecycleWorkPresentationRow {
                    id: item.id,
                    kind: item.kind.to_owned(),
                    title: item.title,
                    detail: item.detail,
                    href: item.href,
                    status: item.status,
                    updated_at: item.updated_at,
                    queue: item.queue.to_owned(),
                    can_act: item.can_act,
                    action_kind: item.action_kind.map(str::to_owned),
                    responsible_queue: item.responsible_queue,
                    next_action: item.next_action,
                    due_at: item.due_at,
                    blocker: item.blocker,
                    relationships: item
                        .relationships
                        .iter()
                        .map(|value| (*value).to_owned())
                        .collect(),
                })
                .collect())
        })
    }

    fn employee_request_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<EmployeeRequestWorkPresentationRow>, BusinessError> {
        Box::pin(async move {
            crate::employee_request_probe::employee_request_rows(connection, current, now).await
        })
    }

    fn quality_alert_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<QualityAlertWorkRow>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let query = QualityAlertQueueQuery {
                company: workspace.company_id.clone(),
                branch: workspace.branch_id.clone(),
                actor: current.user_id().clone(),
                department_scope: workspace.department_id.is_some(),
                read_allowed: current.has_permission("quality.read"),
            };
            let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            // Retained per-source access settles on the alert's hold
            // lineage; the single supply.quality fact is the documented
            // approximation until that resolver lands (same gap class
            // as quality holds).
            let settle_existing = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["supply.quality"],
                        &[
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    if !axis(&axes, "supply.quality", CapabilityPurpose::History) {
                        return Ok(Vec::new());
                    }
                    Some(axis(
                        &axes,
                        "supply.quality",
                        CapabilityPurpose::SettleExisting,
                    ))
                }
            };
            let alerts = read_quality_alert_queue(connection, &query).await?;
            Ok(alerts
                .into_iter()
                .map(|alert| QualityAlertWorkRow {
                    alert,
                    settle_existing,
                })
                .collect())
        })
    }

    fn marketing_candidate_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<MarketingLeadCandidateRow>, BusinessError> {
        Box::pin(async move {
            let actor = crate::marketing::marketing_actor(current)?;
            erpx_marketing_server::public::lead_candidate::lead_candidates(
                &actor,
                &mut erpx_marketing_server::public::lead_candidate::PgMarketingLead,
                connection,
                now,
            )
            .await
        })
    }

    fn stock_count_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<StockCountWorkRow>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let actor = StockCountWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                person_user_ids: current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                has_inventory_read: current.has_permission("inventory.read"),
                has_inventory_prepare: current.has_permission("inventory.prepare"),
                has_inventory_approve: current.has_permission("inventory.approve"),
            };
            // Retained queued-command current-assignment verdict for
            // `inventory.read` (INVENTORY_RD_COUNT_SCOPE_ALLOWED).
            let statement = erpx_inventory_server::public::native_command::read_statement(
                "inventory_rd_count_scope_allowed",
            )
            .ok_or_else(|| -> Error { unavailable::<()>().unwrap_err() })?;
            let verdict_row = sqlx::query(sqlx::AssertSqlSafe(renumber(statement.sql)))
                .bind(assignment.id.as_str())
                .bind(current.user_id().as_str())
                .bind(assignment.role.as_str())
                .bind("inventory.read")
                .bind(workspace.company_id.as_str())
                .bind(workspace.branch_id.as_ref().map(|id| id.as_str()))
                .fetch_one(&mut *connection)
                .await?;
            let current_verdict: bool = verdict_row.try_get("allowed")?;
            let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let access = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["supply.counts"],
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let (new_work, settle_existing, history) = axes_of(&axes, "supply.counts");
                    Some(StockCountSourceAccess {
                        new_work,
                        settle_existing,
                        history,
                        enforced: mode == PackageEnforcementMode::Enforced,
                    })
                }
            };
            // Per-row marked-source overrides (countSourceAccess(id)
            // capability sets for initial-physical rows) are not yet
            // composition-resolved; rows carry the aggregate axes,
            // the documented port seam.
            let rows =
                read_stock_count_work_rows(connection, &actor, access.as_ref(), current_verdict)
                    .await?;
            Ok(rows
                .into_iter()
                .map(|row| StockCountWorkRow {
                    id: row.id,
                    number: row.number,
                    warehouse_name: row.warehouse_name,
                    status: row.status,
                    created_by: row.created_by,
                    prepared_by: row.prepared_by,
                    approved_by: row.approved_by,
                    initial_physical_source: row.initial_physical_source,
                    manufacturing_initial_physical_source: row
                        .manufacturing_initial_physical_source,
                    purchase_new_work: row.purchase_new_work,
                    purchase_settle_existing: row.purchase_settle_existing,
                    updated_at: row.updated_at,
                })
                .collect())
        })
    }

    fn transfer_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<TransferWorkRow>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let actor = TransferWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                person_user_ids: current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                has_inventory_read: current.has_permission("inventory.read"),
            };
            let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let access = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["supply.transfers", "finance.inventory-valuation"],
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let in_scope = finance_current_scope(connection, current).await?;
                    let scoped = |cap: &str, purpose: CapabilityPurpose| {
                        in_scope && axis(&axes, cap, purpose)
                    };
                    Some(TransferSourceAccess {
                        new_work: scoped("supply.transfers", CapabilityPurpose::NewWork),
                        settle_existing: scoped(
                            "supply.transfers",
                            CapabilityPurpose::SettleExisting,
                        ),
                        history: scoped("supply.transfers", CapabilityPurpose::History),
                    })
                }
            };
            let _ = &access;
            let rows = read_transfer_work_rows(connection, &actor, access.as_ref()).await?;
            Ok(rows
                .into_iter()
                .map(|row| TransferWorkRow {
                    id: row.id,
                    number: row.number,
                    source_warehouse_name: row.source_warehouse_name,
                    target_warehouse_name: row.target_warehouse_name,
                    source_branch_id: row.source_branch_id,
                    target_branch_id: row.target_branch_id,
                    delivery_mode: row.delivery_mode,
                    status: row.status,
                    created_by: row.created_by,
                    prepared_by: row.prepared_by,
                    approved_by: row.approved_by,
                    purchase_new_work: row.purchase_new_work,
                    purchase_settle_existing: row.purchase_settle_existing,
                    updated_at: row.updated_at,
                })
                .collect())
        })
    }

    fn expense_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<ExpenseWorkRow>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let actor = ExpenseWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                assignment_id: assignment.id.as_str().to_owned(),
                role: assignment.role.clone(),
                permissions: current.command_iam_metadata().permissions.clone(),
            };
            let mode = people_package_mode()?;
            let purchase = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["people.expenses"],
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let (new_work, settle_existing, history) = axes_of(&axes, "people.expenses");
                    Some(ExpenseWorkPurchase {
                        new_work,
                        settle_existing,
                        history,
                    })
                }
            };
            let mut approval =
                PgExpenseApprovalFull::new(crate::expenses_flow::WorkflowExpenseFlowAdapter::new());
            let rows =
                read_expense_work_rows(connection, &actor, purchase.as_ref(), &mut approval, now)
                    .await?;
            Ok(rows
                .into_iter()
                .map(|row| ExpenseWorkRow {
                    id: row.id,
                    legal_name: row.legal_name,
                    merchant: row.merchant,
                    currency: row.currency,
                    amount_minor: row.amount_minor,
                    tax_minor: row.tax_minor,
                    outstanding_minor: row.outstanding_minor,
                    status: row.status,
                    workflow_version: row.workflow_version,
                    workflow_stage: row.workflow_stage,
                    created_by: row.created_by,
                    prepared_by: row.prepared_by,
                    claimant_user_id: row.claimant_user_id,
                    approved_by: row.approved_by,
                    cancelled_at: row.cancelled_at,
                    current_approver_id: row.current_approver_id,
                    can_decide: row.can_decide,
                    can_post: row.can_post,
                    can_pay: row.can_pay,
                    approval_blocked_reason: row.approval_blocked_reason,
                    expense_purchase_new_work: row.expense_purchase_new_work,
                    expense_purchase_settle_existing: row.expense_purchase_settle_existing,
                    updated_at: row.updated_at,
                })
                .collect())
        })
    }

    fn customer_access_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, CustomerAccessWorkRows, BusinessError> {
        Box::pin(async move {
            let actor = customer_access_actor(current);
            if !actor.has("commerce.sales") || !actor.has("commerce.read") {
                return Ok(CustomerAccessWorkRows {
                    rows: Vec::new(),
                    purchase_new_work: None,
                });
            }
            actor.require_read(now.get())?;
            actor.require_sales(now.get())?;
            let workspace = current.selection().workspace();
            let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let purchase_new_work = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["sales.portal"],
                        &[CapabilityPurpose::NewWork, CapabilityPurpose::History],
                        mode,
                        now,
                    )
                    .await?;
                    if !axis(&axes, "sales.portal", CapabilityPurpose::History) {
                        return Ok(CustomerAccessWorkRows {
                            rows: Vec::new(),
                            purchase_new_work: Some(false),
                        });
                    }
                    Some(axis(&axes, "sales.portal", CapabilityPurpose::NewWork))
                }
            };
            let mut repository =
                erpx_customer_authority_server::public::access::PgCustomerAccess::new(connection);
            let rows = {
                use erpx_customer_authority_server::public::access::CustomerAccessReadRepository as _AccessReadRepo;
                repository.workspace(&actor).await?
            };
            let mut visible = Vec::with_capacity(rows.len());
            for row in rows {
                row.validate_source()?;
                if !actor.in_scope(
                    &row.company_id,
                    row.branch_id.as_deref(),
                    row.department_id.as_deref(),
                ) {
                    continue;
                }
                visible.push(row);
            }
            Ok(CustomerAccessWorkRows {
                rows: visible,
                purchase_new_work,
            })
        })
    }

    fn customer_duplicate_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<DuplicateReviewRow>, BusinessError> {
        Box::pin(async move {
            let actor = customer_access_actor(current);
            if !actor.has("commerce.sales") || !actor.has("commerce.read") {
                return Ok(Vec::new());
            }
            actor.require_read(now.get())?;
            actor.require_sales(now.get())?;
            let mut repository =
                erpx_customer_authority_server::public::duplicates::PgCustomerDuplicateReview::new(
                    connection,
                );
            let rows = {
                use erpx_customer_authority_server::public::duplicates::DuplicateReviewReadRepository as _DupReadRepo;
                repository.workspace(&actor).await?
            };
            Ok(rows
                .into_iter()
                .filter(|row| row.company_id == actor.company_id.as_str())
                .collect())
        })
    }

    fn customer_identity_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<IdentityChangeRow>, BusinessError> {
        Box::pin(async move {
            let actor = customer_access_actor(current);
            if !actor.has("commerce.sales") || !actor.has("commerce.read") {
                return Ok(Vec::new());
            }
            actor.require_read(now.get())?;
            actor.require_sales(now.get())?;
            let mut repository =
                erpx_customer_authority_server::public::identity::PgCustomerIdentity::new(
                    connection,
                );
            let rows = {
                use erpx_customer_authority_server::public::identity::IdentityReadRepository as _IdentityReadRepo;
                repository.workspace(&actor).await?
            };
            Ok(rows
                .into_iter()
                .filter(|row| row.company_id == actor.company_id.as_str())
                .collect())
        })
    }

    fn operations_exception_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<ExceptionWork>, BusinessError> {
        Box::pin(async move {
            let actor = crate::operations::read_actor(current)?;
            let workspace = current.selection().workspace();
            let directory =
                erpx_operations_server::public::queue_read::read_operations_queue_people(
                    &mut *connection,
                    workspace.company_id.as_str(),
                    now.get(),
                )
                .await?;
            let mut repository =
                erpx_operations_server::public::queue_read::PgOperationsRead::new(connection);
            let mut sources =
                erpx_operations_server::public::queue_read::PgOperationsSourceVisibility::new(
                    &actor,
                    current.selection().assignment().id.as_str(),
                    current.selection().assignment().role.clone(),
                    now.get(),
                )
                .with_readable_post(crate::operations::OperationsReadablePostAdapter)
                .with_purchase_history(crate::operations::OperationsPurchaseHistoryAdapter {
                    holding: current.holding_id().clone(),
                })
                .with_assignment_grant(crate::operations::OperationsAssignmentGrantAdapter);
            let mut people = crate::operations::OperationsPeopleSnapshot(
                directory
                    .into_iter()
                    .map(
                        |person| erpx_operations_server::public::queue_read::PersonOption {
                            id: person.id,
                            name: person.name,
                        },
                    )
                    .collect(),
            );
            let data = erpx_operations_server::public::queue_read::operations_workspace(
                &actor,
                &mut repository,
                &mut sources,
                &mut people,
                now.get(),
            )
            .await?;
            let user_id = current.user_id().as_str().to_owned();
            Ok(data
                .exceptions
                .iter()
                .map(|view| {
                    let row = &view.row;
                    let actor = ExceptionActor {
                        user: user_id.clone(),
                        can_review: data.can_review,
                        same_person_owner: current.same_person_user_raw(&row.owner_id),
                        same_person_resolver: row
                            .resolved_by
                            .as_deref()
                            .is_some_and(|id| current.same_person_user_raw(id)),
                    };
                    exception_work(row, &actor, data.can_write)
                })
                .collect())
        })
    }

    fn staff_task_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<StaffTaskWorkRow>, BusinessError> {
        Box::pin(async move {
            let actor = crate::operations::current_staff_actor(current);
            let axes = crate::operations::OperationsPurchaseHistoryAdapter::project_task_axes(
                &mut *connection,
                current.holding_id(),
                &actor.company_id,
                now.get(),
            )
            .await?;
            let mut repository =
                erpx_operations_server::public::staff_tasks::PgStaffTasks::new(connection);
            repository
                .set_project_history(crate::operations::project_list_include(axes));
            let mut sources = erpx_operations_server::public::staff_tasks::PgStaffTaskSources::new(
                crate::operations::StaffWorkFactDelegates {
                    now: now.get(),
                    actor_user_id: actor.user_id.clone(),
                    actor_company_id: actor.company_id.clone(),
                    actor_assignment_id: actor.assignment_id.clone(),
                    actor_role: current.selection().assignment().role.clone(),
                },
            );
            let rows = erpx_operations_server::public::staff_tasks::staff_task_work_rows(
                &actor,
                &mut repository,
                &mut sources,
                now.get(),
            )
            .await?;
            Ok(rows
                .into_iter()
                .map(|row| {
                    let mut permitted_actions = row.permitted_actions;
                    let mut blocked_reason = row.blocked_reason;
                    if row.project_id.is_some() {
                        if let Some((_, new_work, settle_existing)) = axes {
                            let before = permitted_actions.len();
                            permitted_actions.retain(|action| {
                                crate::operations::project_action_qualifies(
                                    action,
                                    new_work,
                                    settle_existing,
                                )
                            });
                            if blocked_reason.is_none()
                                && permitted_actions.is_empty()
                                && before > 0
                            {
                                blocked_reason = Some(
                                    "This retained Project task is available for history."
                                        .to_owned(),
                                );
                            }
                        }
                    }
                    StaffTaskWorkRow {
                        id: row.id,
                        title: row.title,
                        state: row.state,
                        assignee_name: row.assignee_name,
                        assignee_user_id: row.assignee_user_id,
                        creator_user_id: row.creator_user_id,
                        project_title: row.project_title,
                        due_at: row.due_at,
                        updated_at: row.updated_at,
                        permitted_actions,
                        blocked_reason,
                        current_approver_name: row.current_approver_name,
                    }
                })
                .collect())
        })
    }

    fn leave_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<LeaveWorkRow>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let actor = LeaveWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                assignment_id: assignment.id.as_str().to_owned(),
                role: assignment.role.clone(),
                permissions: current.command_iam_metadata().permissions.clone(),
            };
            let mode = people_package_mode()?;
            let purchase = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["people.leave"],
                        &[
                            CapabilityPurpose::NewWork,
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let (new_work, settle_existing, history) = axes_of(&axes, "people.leave");
                    Some(LeaveWorkPurchase {
                        new_work,
                        settle_existing,
                        history,
                        enforced: mode == PackageEnforcementMode::Enforced,
                    })
                }
            };
            let rows = read_leave_work_rows(
                connection,
                &actor,
                purchase.as_ref(),
                &mut PgLeaveApprovalFull::new(),
                now,
            )
            .await?;
            Ok(rows
                .into_iter()
                .map(|row| LeaveWorkRow {
                    id: row.id,
                    number: row.number,
                    state: row.state,
                    start_date: row.start_date,
                    days: row.days,
                    handover_note: row.handover_note,
                    queue: row.queue,
                    is_approval: row.is_approval,
                    current_approver: row.current_approver,
                    blocked_reason: row.blocked_reason,
                    created_by: row.created_by,
                    updated_at: row.updated_at,
                })
                .collect())
        })
    }

    fn supplier_bill_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, SupplierBillWorkRows, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let actor = erpx_finance_server::public::supplier_bill_work::SupplierBillWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                person_user_ids: current
                    .command_iam_metadata()
                    .person_user_ids
                    .iter()
                    .map(|id| id.as_str().to_owned())
                    .collect(),
                has_finance_read: current.has_permission("finance.read"),
                has_finance_write: current.has_permission("finance.write"),
                has_finance_approve: current.has_permission("finance.approve"),
                has_commerce_read: current.has_permission("commerce.read"),
            };
            let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let access = match mode {
                PackageEnforcementMode::Disabled => None,
                _ => {
                    let axes = purchase_axes(
                        connection,
                        current.holding_id(),
                        &workspace.company_id,
                        &["supply.purchasing"],
                        &[
                            CapabilityPurpose::SettleExisting,
                            CapabilityPurpose::History,
                        ],
                        mode,
                        now,
                    )
                    .await?;
                    let in_scope = finance_current_scope(connection, current).await?;
                    Some(
                        erpx_finance_server::public::supplier_bill_work::SupplierBillPurchaseAccess {
                            settle_existing: in_scope
                                && axis(&axes, "supply.purchasing", CapabilityPurpose::SettleExisting),
                            history: in_scope
                                && axis(&axes, "supply.purchasing", CapabilityPurpose::History),
                        },
                    )
                }
            };
            let rows =
                erpx_finance_server::public::supplier_bill_work::read_supplier_bill_work_rows(
                    connection,
                    &actor,
                    access.as_ref(),
                )
                .await?;
            let resolver = erpx_workflow_server::public::flow_resolution::PgOrderFlowResolver::new(
                OrderFlowGuard {
                    holding: current.holding_id().clone(),
                },
                OrderFlowFactsAdapter,
            );
            let flow_actor = flow_resolution_actor(current);
            let mut paired = Vec::with_capacity(rows.len());
            let mut flow_cache: std::collections::HashMap<
                String,
                Option<erpx_finance_server::public::supplier_bill_work::SupplierBillFlowFact>,
            > = std::collections::HashMap::new();
            for row in rows {
                let fact = if matches!(row.status.as_str(), "approved" | "returned") {
                    match flow_cache.get(&row.order_id) {
                        Some(cached) => cached.clone(),
                        None => {
                            let steps = resolver
                                .resolve_order_steps(connection, &flow_actor, &row.order_id, now)
                                .await?;
                            let fact = steps.and_then(|steps| {
                                steps
                                    .into_iter()
                                    .find(|step| step.key == "invoicing")
                                    .map(|step| {
                                        erpx_finance_server::public::supplier_bill_work::SupplierBillFlowFact {
                                            primary_user_id: step.primary_user_id,
                                            primary_name: step.primary_name,
                                            blocker: step.blocker,
                                        }
                                    })
                            });
                            flow_cache.insert(row.order_id.clone(), fact.clone());
                            fact
                        }
                    }
                } else {
                    None
                };
                paired.push((row, fact));
            }
            Ok(SupplierBillWorkRows { rows: paired })
        })
    }

    fn legal_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, LegalWorkRows, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let actor = LegalWorkActor {
                user_id: current.user_id().as_str().to_owned(),
                company_id: workspace.company_id.as_str().to_owned(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                role: assignment.role.clone(),
                permissions: current.command_iam_metadata().permissions.clone(),
            };
            let mode = package_mode("ERPX_LEGAL_PACKAGE_ENFORCEMENT")
                .map_err(PgTransactionError::Business)?;
            let manager = workspace.branch_id.is_none()
                && workspace.department_id.is_none()
                && current.has_permission("legal.manage");
            let scheduled =
                erpx_pms_server::public::feature_availability::scheduled_feature_predicate(
                    "i.company_id",
                    "legal",
                );
            let production = std::env::var("NODE_ENV").as_deref() == Ok("production");
            let engineering_false = erpx_platform_administration_server::public::engineering_verification::engineering_verification_predicate(
                "engineering_subject.company_id",
            ) == "FALSE";
            let prod_gate = production
                && engineering_false
                && scheduled.starts_with("EXISTS(")
                && scheduled.contains(
                    "FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal'",
                );
            let eng_context =
                erpx_platform_administration_server::public::engineering_verification::engineering_verification_context()
                    .is_some();
            // Retained integrationsKind dispatch (records/approvals/tasks
            // share the variant; tasks use the same conditions).
            let scope = if mode != PackageEnforcementMode::Enforced {
                LegalWorkScope::open()
            } else if scheduled == "TRUE" {
                LegalWorkScope {
                    variant: if manager {
                        LegalWorkVariant::Manager
                    } else {
                        LegalWorkVariant::Enforced
                    },
                    scheduled: None,
                }
            } else if prod_gate {
                LegalWorkScope {
                    variant: if manager {
                        LegalWorkVariant::ManagerProd
                    } else {
                        LegalWorkVariant::EnforcedProd
                    },
                    scheduled: None,
                }
            } else if eng_context && scheduled.contains("engineering_verification_contexts") {
                LegalWorkScope {
                    variant: if manager {
                        LegalWorkVariant::EngManager
                    } else {
                        LegalWorkVariant::EngEnforced
                    },
                    scheduled: Some(scheduled.clone()),
                }
            } else {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "LEGAL_WORK_UNAVAILABLE",
                    "The Legal work rows are unavailable.",
                )
                .into());
            };
            let bundle = read_legal_work_rows(connection, &actor, &scope, now.get()).await?;
            if mode != PackageEnforcementMode::Enforced {
                return Ok(convert_legal_bundles(bundle));
            }
            // Enforced filter stage: resolve per-item can-act facts from
            // the registered work-rows read, mirroring
            // filterLegalPurchasedWork dispatch exactly.
            let capabilities = [
                "legal.contracts",
                "legal.documents",
                "legal.matters",
                "legal.obligations",
                "legal.access",
            ];
            let axes = purchase_axes(
                connection,
                current.holding_id(),
                &workspace.company_id,
                &capabilities,
                &[
                    CapabilityPurpose::NewWork,
                    CapabilityPurpose::SettleExisting,
                ],
                mode,
                now,
            )
            .await?;
            let axis_of = |cap: &str, purpose: CapabilityPurpose| axis(&axes, cap, purpose);
            let requester = assignment.role == "legal_requester";
            let vis = if requester { "r" } else { "n" };
            let built_gate = production
                && engineering_false
                && scheduled.starts_with("EXISTS(")
                && scheduled.contains(
                    "FROM company_feature_rollouts f WHERE f.company_id=i.company_id AND f.module_id='legal'",
                )
                && scheduled.contains("company_release_acceptances")
                && contains_release_version(&scheduled);
            let (kind, extra_binds): (String, Vec<serde_json::Value>) = if scheduled == "TRUE" {
                (
                    format!(
                        "legal_rd_work_rows_{vis}_{}",
                        if manager { "mgr" } else { "enf" }
                    ),
                    Vec::new(),
                )
            } else if prod_gate {
                (
                    format!(
                        "legal_rd_work_rows_{vis}_{}_prod",
                        if manager { "mgr" } else { "enf" }
                    ),
                    Vec::new(),
                )
            } else if built_gate {
                (
                    format!(
                        "legal_rd_work_rows_{vis}_{}_built",
                        if manager { "mgr" } else { "enf" }
                    ),
                    vec![serde_json::Value::String(scheduled.clone())],
                )
            } else if eng_context && scheduled.contains("engineering_verification_contexts") {
                (
                    format!("legal_rd_work_rows_{vis}_eng"),
                    vec![
                        serde_json::Value::String(if manager { "mgr" } else { "enf" }.to_owned()),
                        serde_json::Value::String(scheduled.clone()),
                    ],
                )
            } else {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "LEGAL_WORK_UNAVAILABLE",
                    "The Legal work rows are unavailable.",
                )
                .into());
            };
            let mut ids: Vec<String> = Vec::new();
            for record in &bundle.records {
                if !ids.iter().any(|id| id == &record.id) {
                    ids.push(record.id.clone());
                }
            }
            for task in &bundle.tasks {
                let key = format!("legal-task:{}", task.id);
                if !ids.iter().any(|id| id == &key) {
                    ids.push(key);
                }
            }
            for approval in &bundle.approvals {
                let key = format!("legal-approval:{}", approval.id);
                if !ids.iter().any(|id| id == &key) {
                    ids.push(key);
                }
            }
            if ids.is_empty() {
                return Ok(convert_legal_bundles(bundle));
            }
            let branch = workspace
                .branch_id
                .as_ref()
                .map(|id| serde_json::Value::String(id.as_str().to_owned()))
                .unwrap_or(serde_json::Value::Null);
            let department = workspace
                .department_id
                .as_ref()
                .map(|id| serde_json::Value::String(id.as_str().to_owned()))
                .unwrap_or(serde_json::Value::Null);
            let mut binds: Vec<serde_json::Value> = vec![
                serde_json::Value::String(current.user_id().as_str().to_owned()),
                serde_json::Value::String(ids.join(",")),
                serde_json::Value::String(workspace.company_id.as_str().to_owned()),
                branch.clone(),
                branch,
                department.clone(),
                department,
                serde_json::Value::String(current.user_id().as_str().to_owned()),
            ];
            if requester {
                binds.push(serde_json::Value::String(
                    current.user_id().as_str().to_owned(),
                ));
            }
            binds.extend(extra_binds);
            let planned =
                erpx_legal_server::public::legal_read_plan::plan_legal_read(&kind, &binds)
                    .map_err(PgTransactionError::Business)?;
            let mut query = sqlx::query(sqlx::AssertSqlSafe(renumber(&planned.sql)));
            for value in &planned.values {
                query = match value {
                    serde_json::Value::Null => query.bind(Option::<String>::None),
                    serde_json::Value::Bool(flag) => query.bind(flag),
                    serde_json::Value::Number(number) => match number.as_i64() {
                        Some(int) => query.bind(int),
                        None => {
                            return Err(BusinessError::new(
                                FailureKind::Unavailable,
                                "LEGAL_WORK_UNAVAILABLE",
                                "The Legal work rows are unavailable.",
                            )
                            .into());
                        }
                    },
                    serde_json::Value::String(text) => query.bind(text.clone()),
                    _ => {
                        return Err(BusinessError::new(
                            FailureKind::Unavailable,
                            "LEGAL_WORK_UNAVAILABLE",
                            "The Legal work rows are unavailable.",
                        )
                        .into());
                    }
                };
            }
            let fact_rows = query.fetch_all(&mut *connection).await?;
            let mut facts: std::collections::BTreeMap<String, bool> =
                std::collections::BTreeMap::new();
            for row in &fact_rows {
                let work_id: String = row.try_get("work_id")?;
                let source: String = row.try_get("source")?;
                let kind: String = row.try_get("kind")?;
                let can_edit: bool = row.try_get("can_edit")?;
                let capability = match kind.as_str() {
                    "contract" | "template" => "legal.contracts",
                    "request" | "matter" | "counsel" | "ip" => "legal.matters",
                    _ => "legal.obligations",
                };
                let flags_ok = axis_of(capability, CapabilityPurpose::NewWork)
                    && axis_of(capability, CapabilityPurpose::SettleExisting);
                let source_ok = if source == "record" {
                    axis_of(capability, CapabilityPurpose::NewWork)
                } else {
                    axis_of(capability, CapabilityPurpose::SettleExisting)
                };
                let can_act = flags_ok
                    && source_ok
                    && (source != "approval"
                        || axis_of("legal.documents", CapabilityPurpose::SettleExisting))
                    && (source != "task"
                        || axis_of("legal.obligations", CapabilityPurpose::SettleExisting))
                    && (if source == "approval" {
                        current.has_permission("legal.approve")
                    } else {
                        can_edit && current.has_permission("legal.edit")
                    });
                facts.insert(work_id, can_act);
            }
            let bundle = filter_legal_work_rows(bundle, Some(&facts));
            Ok(LegalWorkRows {
                records: bundle
                    .records
                    .into_iter()
                    .map(|row| LegalWorkRow {
                        id: row.id,
                        title: row.title,
                        kind: row.kind,
                        state: row.state,
                        owner_id: row.owner_id,
                        updated_at: row.updated_at,
                        purchase_can_act: row.purchase_can_act,
                    })
                    .collect(),
                tasks: bundle
                    .tasks
                    .into_iter()
                    .map(|row| LegalAssignedTaskWorkRow {
                        id: row.id,
                        item_id: row.item_id,
                        title: row.title,
                        record_title: row.record_title,
                        state: row.state,
                        updated_at: row.updated_at,
                        purchase_can_act: row.purchase_can_act,
                    })
                    .collect(),
                approvals: bundle
                    .approvals
                    .into_iter()
                    .map(|row| LegalApprovalWorkRow {
                        id: row.id,
                        title: row.title,
                        updated_at: row.updated_at,
                        purchase_can_act: row.purchase_can_act,
                    })
                    .collect(),
            })
        })
    }

    fn benefit_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, BenefitWorkRows, BusinessError> {
        Box::pin(async move {
            let actor = crate::benefits::benefits_actor(current)?;
            let company = actor.company_id.clone();
            let (worker, names, _person) = crate::benefits::benefits_people(
                connection,
                &company,
                current.user_id().as_str(),
                &[],
            )
            .await?;
            let (entitlement, _witness) = crate::benefits::benefits_entitlement(
                connection,
                &current.holding_id().clone(),
                &company,
                now,
            )
            .await?;
            let mut repository = PgBenefitsWorkspaceRead::new(connection);
            let mut people = crate::benefits::BenefitsPeopleSnapshot { worker, names };
            let mut entitlement_port = crate::benefits::BenefitsEntitlementSnapshot(entitlement);
            let rows = benefit_work(
                &actor,
                &mut repository,
                &mut people,
                &mut entitlement_port,
                now,
            )
            .await
            .map_err(PgTransactionError::Business)?;
            Ok(BenefitWorkRows {
                rows: rows
                    .rows
                    .into_iter()
                    .map(|row| BenefitElectionWorkRow {
                        election: row.election,
                        acknowledged_by: row.acknowledged_by,
                    })
                    .collect(),
                settle_existing: rows.settle_existing,
            })
        })
    }

    fn quality_hold_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<QualityHold>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let quality_read = current.has_permission("quality.read");
            let permissions: Vec<String> = if quality_read {
                vec!["quality.read".to_owned()]
            } else {
                Vec::new()
            };
            let actor = erpx_quality_server::public::quality_read::QualityActor {
                user_id: current.user_id().clone(),
                company_id: workspace.company_id.clone(),
                branch_id: workspace.branch_id.clone(),
                department_id: workspace.department_id.clone(),
                permissions: permissions.clone(),
            };
            if erpx_quality_server::public::quality_work::quality_work_rows_denied(&actor) {
                return Ok(Vec::new());
            }
            let mode = package_mode("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")?;
            let mapped = match mode {
                PackageEnforcementMode::Disabled => {
                    erpx_quality_server::public::quality_http::lock_quality_read_sources(
                        connection,
                    )
                    .await?;
                    erpx_quality_server::public::quality_work::MappedSourceAccess::new()
                }
                _ => {
                    // Retained lock order: commerce quality-source
                    // locks first, then the Quality read-source locks,
                    // before the first snapshot in this unit.
                    let commerce_lock =
                        erpx_commerce_server::public::native_commerce_lock_sql::lock_plan(
                            "commerce_lock_quality_sources",
                        )
                        .ok_or_else(|| -> Error {
                            BusinessError::new(
                                FailureKind::Unavailable,
                                "QUALITY_ORIGIN_UNAVAILABLE",
                                "The Quality origin read is unavailable.",
                            )
                            .into()
                        })?;
                    sqlx::query(sqlx::AssertSqlSafe(commerce_lock))
                        .execute(&mut *connection)
                        .await?;
                    erpx_quality_server::public::quality_http::lock_quality_read_sources(
                        connection,
                    )
                    .await?;
                    let capabilities = [
                        "supply.quality",
                        "supply.receiving",
                        "supply.stock",
                        "sales.orders",
                        "inventory.stock-core",
                    ];
                    let catalogue = current_package_catalogue()?;
                    let facts = PgCompanyPurchaseReader::new(
                        current.holding_id().clone(),
                        workspace.company_id.clone(),
                        &mut *connection,
                        &catalogue,
                    )
                    .read(&workspace.company_id)
                    .await?;
                    let accesses =
                        erpx_commercial_server::public::capability_decision::purchased_accesses(
                            &catalogue,
                            &facts,
                            workspace.company_id.as_str(),
                            &capabilities
                                .iter()
                                .map(|cap| (*cap).to_owned())
                                .collect::<Vec<_>>(),
                            mode,
                            now,
                        )?;
                    let mut prepared = std::collections::BTreeMap::new();
                    for capability in capabilities {
                        if let Some(access) = accesses.get(capability) {
                            prepared.insert(
                                capability.to_owned(),
                                erpx_quality_server::public::quality_purchase_source::CapabilityAxes {
                                    new_work: access.new_work,
                                    settle_existing: access.settle_existing,
                                    history: access.history,
                                },
                            );
                        }
                    }
                    let revision = accesses
                        .get("supply.quality")
                        .map(|access| access.revision.clone())
                        .unwrap_or_default();
                    let prepared_axes = PreparedQualityAxes {
                        axes: prepared,
                        revision,
                    };
                    let source_actor =
                        erpx_quality_server::public::quality_purchase_source::QualitySourceActor {
                            user_id: current.user_id().as_str().to_owned(),
                            assignment_id: assignment.id.as_str().to_owned(),
                            role: assignment.role.clone(),
                            company_id: workspace.company_id.as_str().to_owned(),
                            branch_id: workspace
                                .branch_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            department_id: workspace
                                .department_id
                                .as_ref()
                                .map(|value| value.as_str().to_owned()),
                            permissions,
                        };
                    let mut origin = QualityOriginAdapter(
                        erpx_commerce_server::public::quality_hold_origin::PgQualityHoldOriginResolver,
                    );
                    let mut read = erpx_quality_server::public::quality_http::PgQualityRead {
                        connection: &mut *connection,
                    };
                    let data = {
                        use erpx_quality_server::public::quality_read::QualityReadRepository as _;
                        read.workspace(&workspace.company_id, workspace.branch_id.as_ref())
                            .await?
                    };
                    let mut mapped =
                        erpx_quality_server::public::quality_work::MappedSourceAccess::new();
                    for hold in &data.holds {
                        let access =
                            erpx_quality_server::public::quality_purchase_source::quality_source_access_pg(
                                &mut *connection,
                                &source_actor,
                                Some(&hold.id),
                                &mut origin,
                                &prepared_axes,
                            )
                            .await?;
                        mapped = mapped.with(&hold.id, Some(access));
                    }
                    mapped
                }
            };
            erpx_quality_server::public::quality_work::read_quality_hold_rows(
                connection, &actor, &mapped,
            )
            .await
            .map_err(PgTransactionError::Business)
        })
    }

    fn collaboration_action_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<ActionWork>, BusinessError> {
        Box::pin(async move {
            let _ = now;
            let selected = current.selection();
            let workspace = selected.workspace();
            let statement = action_cards_statement(
                workspace.company_id.as_str(),
                workspace.branch_id.as_ref().map(|id| id.as_str()),
                workspace.department_id.as_ref().map(|id| id.as_str()),
            )?;
            let mut query = sqlx::query(sqlx::AssertSqlSafe(renumber(&statement.sql)));
            for value in &statement.values {
                query = match value {
                    serde_json::Value::Null => query.bind(Option::<String>::None),
                    serde_json::Value::Bool(flag) => query.bind(*flag),
                    serde_json::Value::Number(number) => match number.as_i64() {
                        Some(int) => query.bind(int),
                        None => query.bind(number.as_f64().unwrap_or_default()),
                    },
                    serde_json::Value::String(text) => query.bind(text.clone()),
                    other => query.bind(other.to_string()),
                };
            }
            let rows = query.fetch_all(&mut *connection).await?;
            let user_id = current.user_id().as_str().to_owned();
            let can_review = current.has_permission("records.review");
            let mut items = Vec::with_capacity(rows.len());
            for row in &rows {
                let input = ActionWorkInput {
                    id: row.try_get("id")?,
                    title: row.try_get("title")?,
                    source_type: row.try_get("source_type")?,
                    source_id: row.try_get("source_id")?,
                    status: row.try_get("status")?,
                    owner_id: row.try_get("owner_id")?,
                    created_by: row.try_get("created_by")?,
                    owner_eligible: row.try_get("owner_eligible")?,
                    due_at: row.try_get("due_at")?,
                    updated_at: row.try_get("updated_at")?,
                };
                items.push(action_work(&input, &user_id, can_review));
            }
            Ok(items)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(key: &str) -> EnrichedFlowFact {
        EnrichedFlowFact {
            can_act: false,
            has_current: true,
            current_action: None,
            current_team_name: Some("Team".into()),
            current_primary: None,
            blocker: None,
            step_primary_user_ids: vec![],
            history_actor_names: vec![],
            history_actor_user_ids: vec![],
            can_manage: false,
            current_key: Some(key.to_owned()),
            state: Some("in_review".into()),
            route_blocked_reason: None,
        }
    }

    fn assert_unavailable(result: Result<Vec<OtherFlowResolved>, Error>) {
        match result {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.kind, FailureKind::Unavailable);
                assert_eq!(error.code, "WORK_PROBE_UNAVAILABLE");
            }
            other => panic!("expected unavailable, got {other:?}"),
        }
    }

    #[test]
    fn resolved_or_unavailable_keeps_all_facts_in_order() {
        let resolved = resolved_or_unavailable(
            vec![Some(fact("submitted")), Some(fact("in_review"))],
            2,
        )
        .unwrap();
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[0].fact.current_key.as_deref(), Some("submitted"));
        assert_eq!(resolved[1].fact.current_key.as_deref(), Some("in_review"));
        assert!(resolved_or_unavailable(vec![], 0).unwrap().is_empty());
    }

    #[test]
    fn resolved_or_unavailable_fails_loud_on_any_missing_fact() {
        assert_unavailable(resolved_or_unavailable(
            vec![Some(fact("submitted")), None, Some(fact("in_review"))],
            3,
        ));
        assert_unavailable(resolved_or_unavailable(
            vec![Some(fact("submitted")), None],
            2,
        ));
        assert_unavailable(resolved_or_unavailable(vec![None], 1));
        assert_unavailable(resolved_or_unavailable(vec![Some(fact("submitted"))], 2));
        assert_unavailable(resolved_or_unavailable(
            vec![Some(fact("submitted")), Some(fact("in_review"))],
            1,
        ));
    }
}
