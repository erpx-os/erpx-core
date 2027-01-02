//! Native Manufacturing order material-issue and QC-pass composition.
//!
//! Material issue (`issue`) and independent QC acceptance (`pass-qc`) own the
//! Inventory lot posting through `erpx_manufacturing_server::public::lots`,
//! the retained Finance production-costing guards/journal and the Files
//! evidence binding inside one serializable Holding transaction. The remaining
//! order actions stay on the retained Manufacturing TypeScript command until
//! their native ports exist.
use crate::finance_journal_actor::{command_actor, finance_actor};
use crate::manufacturing::manufacturing_purchase_mode;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, PurchaseWitness, current_package_catalogue, lock_commercial_authority_sources,
};
use erpx_files_server::public::business_evidence::{
    PgBusinessEvidenceFiles, evidence_context, lock_business_evidence_sources, policy_fact,
};
use erpx_finance_server::public::{
    FinanceActor, FinanceCollation, JournalAuthority, JournalDraft, JournalError, JournalStatus,
    PgJournalPreparation, PgJournalStore, embedded_currency_rules,
    money_snapshot::{
        MoneySnapshotInput, PreparedMoneySnapshot, lock_money_snapshot_sources,
        prepare_money_snapshot,
    },
    prepare_journal,
};
use erpx_identity_access_server::public::{
    DeviceProof,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_manufacturing_server::public::lots::{
    LotPosting, MaterialAllocation, MaterialLotRequest, OutputAllocation, OutputLotInput,
    OutputLotRequest, PgManufacturingLots, TrackingMode, plan_material_lots, plan_output_lots,
    post_material_lots, post_output_lots, scaled_amount,
};
use erpx_manufacturing_server::public::production_order_command::{
    ProductionOrderActor, ProductionOrderPostingFuture, ProductionOrderReportPostingPort,
    ReportPostingPrepared, ReportPostingRequest,
};
use erpx_records_server::public::business_evidence::{
    BusinessEvidenceRequest, prepare_business_evidence,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId,
    IdentifierSource, RecordId, TimestampMillis, UserId,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandJson, CommandOutcome, PgCommandAuthority,
    PgCommandLedger, PgOwnerCommandEffects, WorkflowOutput, WorkflowRequest,
};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

#[cfg(test)]
#[path = "../../../tests/support/rust-postgres.rs"]
mod fixture;

const ISSUE_CAPABILITIES: &[&str] = &[
    "manufacturing.execution",
    "manufacturing.materials",
    "inventory.stock-core",
    "manufacturing.costs",
    "finance.production-costing",
];
const PASS_QC_CAPABILITIES: &[&str] = &[
    "manufacturing.execution",
    "quality.production",
    "manufacturing.costs",
    "finance.production-costing",
    "inventory.stock-core",
];
const CANCEL_CAPABILITIES: &[&str] = &[
    "manufacturing.execution",
    "manufacturing.materials",
    "inventory.stock-core",
];
const SCRAP_CAPABILITIES: &[&str] = &[
    "manufacturing.execution",
    "quality.production",
    "manufacturing.costs",
    "finance.production-costing",
];
const CANCEL_REVERSAL_CAPABILITIES: &[&str] = &[
    "manufacturing.costs",
    "finance.production-costing",
];

fn cancel_reversal_capabilities(status: &str, total: i64) -> Option<&'static [&'static str]> {
    if status == "in_progress" && total > 0 {
        Some(CANCEL_REVERSAL_CAPABILITIES)
    } else {
        None
    }
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

fn journal_error(e: PgTransactionError<JournalError>) -> Error {
    match e {
        PgTransactionError::Persistence(e) => PgTransactionError::Persistence(e),
        PgTransactionError::Business(e) => BusinessError::new(
            e.kind,
            e.code,
            "The production Finance posting is unavailable.",
        )
        .into(),
    }
}

/// Whole-day UTC date from epoch milliseconds (civil-from-days).
fn utc_date(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if !value.is_ascii() || bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits =
        |range: std::ops::Range<usize>| value[range].bytes().all(|byte| byte.is_ascii_digit());
    if !(digits(0..4) && digits(5..7) && digits(8..10)) {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(0);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    day <= days[(month - 1) as usize]
}

fn decimal_minor(value: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let value = value.abs();
    format!("{sign}{}.{:02}", value / 100, value % 100)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManufacturingOrderAction {
    Issue,
    PassQc,
    Cancel,
    Scrap,
}

impl ManufacturingOrderAction {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "issue" => Some(Self::Issue),
            "pass-qc" => Some(Self::PassQc),
            "cancel" => Some(Self::Cancel),
            "scrap" => Some(Self::Scrap),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Issue => "issue",
            Self::PassQc => "pass-qc",
            Self::Cancel => "cancel",
            Self::Scrap => "scrap",
        }
    }

    fn status(self) -> &'static str {
        match self {
            Self::Issue => "in_progress",
            Self::PassQc => "completed",
            Self::Cancel => "cancelled",
            Self::Scrap => "cancelled",
        }
    }

    fn permission(self) -> &'static str {
        match self {
            Self::Issue => "records.write",
            Self::PassQc => "records.review",
            Self::Cancel => "records.write",
            Self::Scrap => "records.review",
        }
    }

    fn capabilities(self) -> &'static [&'static str] {
        match self {
            Self::Issue => ISSUE_CAPABILITIES,
            Self::PassQc => PASS_QC_CAPABILITIES,
            Self::Cancel => CANCEL_CAPABILITIES,
            Self::Scrap => SCRAP_CAPABILITIES,
        }
    }
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireMaterialAllocation {
    product_id: String,
    lot_id: String,
    quantity: String,
    balance_version: i64,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireOutputAllocation {
    quantity: String,
    #[serde(default)]
    lot_code: Option<String>,
    #[serde(default)]
    serial_number: Option<String>,
    #[serde(default)]
    expiry_date: Option<String>,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManufacturingOrderInput {
    pub expected_version: i64,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub entry_date: Option<String>,
    #[serde(default)]
    pub material_lot_allocations: Vec<WireMaterialAllocation>,
    #[serde(default)]
    pub output_lot_allocations: Vec<WireOutputAllocation>,
    #[serde(default)]
    pub attachment_set_ids: Vec<String>,
}

impl ManufacturingOrderInput {
    fn validate(&self, action: ManufacturingOrderAction) -> Result<(), BusinessError> {
        if self.expected_version < 1 {
            return Err(invalid(
                "MANUFACTURING_ORDER_INVALID",
                "Use the current order version.",
            ));
        }
        let reason = self.reason.as_deref().unwrap_or("").trim();
        if reason.chars().count() < 3 || reason.chars().count() > 3000 {
            return Err(invalid(
                "MANUFACTURING_REASON_REQUIRED",
                "Record a reason of 3 to 3000 characters.",
            ));
        }
        if let Some(entry) = &self.entry_date
            && !valid_date(entry)
        {
            return Err(invalid(
                "MANUFACTURING_ORDER_INVALID",
                "Use a valid entry date.",
            ));
        }
        if self.attachment_set_ids.len() > 10 {
            return Err(invalid(
                "MANUFACTURING_ATTACHMENT_LIMIT",
                "Attach at most ten evidence sets.",
            ));
        }
        if action == ManufacturingOrderAction::Issue && self.material_lot_allocations.len() > 500 {
            return Err(invalid(
                "MANUFACTURING_LOT_LIMIT",
                "Select at most five hundred material lots.",
            ));
        }
        if action == ManufacturingOrderAction::PassQc && self.output_lot_allocations.len() > 500 {
            return Err(invalid(
                "MANUFACTURING_LOT_LIMIT",
                "Select at most five hundred output lots.",
            ));
        }
        if action == ManufacturingOrderAction::PassQc {
            let identity_invalid = |identity: &Option<String>| {
                identity.as_deref().is_some_and(|text| {
                    let trimmed = text.trim();
                    trimmed.is_empty() || trimmed.chars().count() > 120
                })
            };
            for allocation in &self.output_lot_allocations {
                let invalid_expiry = allocation
                    .expiry_date
                    .as_deref()
                    .is_some_and(|expiry| !valid_date(expiry));
                if identity_invalid(&allocation.lot_code)
                    || identity_invalid(&allocation.serial_number)
                    || invalid_expiry
                {
                    return Err(invalid(
                        "MANUFACTURING_LOT_INVALID",
                        "Select output lot codes and quantities.",
                    ));
                }
            }
        }
        if action == ManufacturingOrderAction::Cancel
            && (!self.material_lot_allocations.is_empty()
                || !self.output_lot_allocations.is_empty())
            || (action == ManufacturingOrderAction::Scrap
                && (!self.material_lot_allocations.is_empty()
                    || !self.output_lot_allocations.is_empty()))
        {
            return Err(invalid(
                "MANUFACTURING_ORDER_INVALID",
                "Cancellation and scrap do not post material or output lots.",
            ));
        }
        Ok(())
    }

    fn material_allocations(&self) -> Result<Vec<MaterialAllocation>, BusinessError> {
        self.material_lot_allocations
            .iter()
            .map(|allocation| {
                erpx_manufacturing_server::public::lots::parse_material_allocation(
                    &allocation.product_id,
                    &allocation.lot_id,
                    &allocation.quantity,
                    allocation.balance_version,
                )
                .ok_or_else(|| {
                    invalid(
                        "MANUFACTURING_LOT_INVALID",
                        "Select current material lots and quantities.",
                    )
                })
            })
            .collect()
    }

    fn output_allocations(&self) -> Result<Vec<OutputAllocation>, BusinessError> {
        self.output_lot_allocations
            .iter()
            .map(|allocation| {
                erpx_manufacturing_server::public::lots::parse_output_allocation(
                    &allocation.quantity,
                    allocation.lot_code.as_deref().map(str::trim),
                    allocation.serial_number.as_deref().map(str::trim),
                    allocation.expiry_date.as_deref(),
                )
                .ok_or_else(|| {
                    invalid(
                        "MANUFACTURING_LOT_INVALID",
                        "Select output lot codes and quantities.",
                    )
                })
            })
            .collect()
    }

    fn entry_date(&self, now: i64) -> String {
        self.entry_date.clone().unwrap_or_else(|| utc_date(now))
    }
}

#[derive(Serialize)]
struct ManufacturingOrderResult {
    id: String,
    status: String,
    version: i64,
    #[serde(rename = "journalId")]
    journal_id: Option<String>,
}

pub struct ManufacturingOrderOutcome {
    pub result: CommandJson,
    pub context: Value,
}

#[derive(Clone)]
pub struct ManufacturingOrderCommand<C> {
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub clock: Arc<C>,
}

#[derive(Clone)]
struct OrderSources;

impl HoldingWorkSourcePreparation for OrderSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c).await?;
            sqlx::query(
                "LOCK TABLE finance_journals,finance_journal_lines,finance_periods,\
                 finance_accounts,finance_charts,manufacturing_orders,\
                 manufacturing_material_reservations,manufacturing_order_postings,\
                 manufacturing_cost_movements,commerce_stock,inventory_lots,\
                 inventory_lot_balances IN SHARE ROW EXCLUSIVE MODE",
            )
            .execute(&mut *c)
            .await?;
            lock_business_evidence_sources(c).await?;
            lock_money_snapshot_sources(c).await?;
            Ok(())
        })
    }
}

struct Authority<'a, C> {
    current: &'a AuthorizedWorkContext,
    request: &'a WorkflowRequest,
    clock: &'a C,
    catalogue: CommercialCatalogue,
    purchase: Option<PurchaseWitness>,
    mode: PackageEnforcementMode,
    capabilities: &'static [&'static str],
    purpose: CapabilityPurpose,
    permission: &'static str,
}

impl<C: Clock + Sync> PgCommandAuthority for Authority<'_, C> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        HoldingWorkSourcePreparation::prepare(&OrderSources, c).await
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        r: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        if r.key != self.request.key
            || r.operation != self.request.operation
            || r.record_id != self.request.record_id
            || r.input.as_str() != self.request.input.as_str()
        {
            return Err(conflict(
                "MANUFACTURING_ORDER_CONTEXT_CHANGED",
                "Review the production command before retrying.",
            )
            .into());
        }
        Ok(command_actor(self.current)?)
    }

    async fn verify_command(
        &mut self,
        c: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
        disposition: CommandDisposition,
    ) -> Result<(), Error> {
        self.current.require_permission(self.permission)?;
        if &command_actor(self.current)? != actor {
            return Err(conflict(
                "MANUFACTURING_ORDER_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before retrying.",
            )
            .into());
        }
        if self.mode == PackageEnforcementMode::Disabled {
            return Ok(());
        }
        let now = self.clock.now();
        let purpose = match disposition {
            CommandDisposition::Replay => CapabilityPurpose::History,
            CommandDisposition::Execute => self.purpose,
        };
        let mut reader = PgCompanyPurchaseReader::new(
            self.current.holding_id().clone(),
            actor.company_id.clone(),
            c,
            &self.catalogue,
        );
        if let Some(witness) = &self.purchase {
            reader.revalidate(witness, now).await?.require_allowed()?;
        } else {
            self.purchase = Some(
                reader
                    .inspect(
                        &PurchaseRequest {
                            capabilities: self
                                .capabilities
                                .iter()
                                .map(|capability| (*capability).to_owned())
                                .collect(),
                            purpose,
                            mode: self.mode,
                        },
                        now,
                    )
                    .await?
                    .require_allowed()?
                    .clone(),
            );
        }
        Ok(())
    }
}

#[derive(Clone)]
struct OrderFacts {
    id: String,
    warehouse_id: String,
    specification_id: String,
    planned_quantity_milli: i64,
    batch_quantity_milli: i64,
    output_product_id: String,
    output_tracking_mode: String,
    status: String,
    material_cost_minor: i64,
    labor_cost_minor: i64,
    overhead_cost_minor: i64,
    reported_output_milli: Option<i64>,
    version: i64,
}

#[derive(Clone)]
struct LineFacts {
    product_id: String,
    quantity_milli: i64,
    tracking_mode: String,
}

#[derive(Clone)]
struct IssueLinePlan {
    product_id: String,
    reservation_id: String,
    amount_milli: i64,
    stock_version: i64,
    value_minor: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ReturnLinePlan {
    product_id: String,
    quantity_milli: i64,
    value_minor: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LotReturnPlan {
    product_id: String,
    lot_id: String,
    quantity_milli: i64,
    value_minor: i64,
}

fn plan_cancel_return(
    issue_moves: &[(String, i64, i64)],
    material_cost_minor: i64,
) -> Result<Vec<ReturnLinePlan>, Error> {
    let changed = || {
        conflict(
            "MANUFACTURING_ORDER_CONTEXT_CHANGED",
            "Issued material changed. Reload and retry.",
        )
    };
    let mut plans = Vec::with_capacity(issue_moves.len());
    let mut total = 0_i64;
    for (product_id, quantity_milli, value_minor) in issue_moves {
        if product_id.is_empty() || *quantity_milli >= 0 || *value_minor > 0 {
            return Err(changed().into());
        }
        let quantity = quantity_milli.checked_neg().ok_or_else(changed)?;
        let value = value_minor.checked_neg().ok_or_else(changed)?;
        total = total.checked_add(value).ok_or_else(changed)?;
        plans.push(ReturnLinePlan {
            product_id: product_id.clone(),
            quantity_milli: quantity,
            value_minor: value,
        });
    }
    if total != material_cost_minor {
        return Err(changed().into());
    }
    Ok(plans)
}

fn issue_stock_version(prepared: i64, current: i64) -> Option<i64> {
    if current == prepared || prepared.checked_add(1) == Some(current) {
        Some(current)
    } else {
        None
    }
}

async fn read_order(
    c: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
    id: &str,
) -> Result<Option<OrderFacts>, Error> {
    let row = sqlx::query(
        "SELECT o.id,o.warehouse_id,o.specification_id,o.planned_quantity_milli,\
         s.batch_quantity_milli,s.output_product_id,p.tracking_mode output_tracking_mode,\
         o.status,o.material_cost_minor,o.labor_cost_minor,o.overhead_cost_minor,\
         o.reported_output_milli,o.version \
         FROM manufacturing_orders o \
         JOIN manufacturing_specifications s ON s.id=o.specification_id \
         JOIN commerce_products p ON p.id=s.output_product_id \
         WHERE o.id=$1 AND o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$3) \
         FOR UPDATE OF o",
    )
    .bind(id)
    .bind(company)
    .bind(branch)
    .fetch_optional(&mut *c)
    .await?;
    row.map(|row| {
        Ok::<_, Error>(OrderFacts {
            id: row.try_get("id")?,
            warehouse_id: row.try_get("warehouse_id")?,
            specification_id: row.try_get("specification_id")?,
            planned_quantity_milli: row.try_get("planned_quantity_milli")?,
            batch_quantity_milli: row.try_get("batch_quantity_milli")?,
            output_product_id: row.try_get("output_product_id")?,
            output_tracking_mode: row.try_get("output_tracking_mode")?,
            status: row.try_get("status")?,
            material_cost_minor: row.try_get("material_cost_minor")?,
            labor_cost_minor: row.try_get("labor_cost_minor")?,
            overhead_cost_minor: row.try_get("overhead_cost_minor")?,
            reported_output_milli: row.try_get("reported_output_milli")?,
            version: row.try_get("version")?,
        })
    })
    .transpose()
}

async fn read_lines(c: &mut PgConnection, specification_id: &str) -> Result<Vec<LineFacts>, Error> {
    let rows = sqlx::query(
        "SELECT l.product_id,l.quantity_milli,p.tracking_mode \
         FROM manufacturing_specification_lines l \
         JOIN commerce_products p ON p.id=l.product_id \
         WHERE l.specification_id=$1 ORDER BY l.ordinal",
    )
    .bind(specification_id)
    .fetch_all(&mut *c)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok::<_, Error>(LineFacts {
                product_id: row.try_get("product_id")?,
                quantity_milli: row.try_get("quantity_milli")?,
                tracking_mode: row.try_get("tracking_mode")?,
            })
        })
        .collect()
}

struct ApprovedProfile {
    id: String,
    chart_id: String,
    inventory_account_id: String,
    wip_account_id: String,
    labor_account_id: String,
    overhead_account_id: String,
    scrap_account_id: String,
    version: i64,
    currency: String,
    account_snapshot: String,
}

async fn read_approved_profile(
    c: &mut PgConnection,
    company: &str,
) -> Result<ApprovedProfile, Error> {
    let row = sqlx::query(
        "SELECT id,chart_id,inventory_account_id,wip_account_id,labor_account_id,\
         overhead_account_id,scrap_account_id,version,currency,\
         json_build_object('inventory',inventory_account_id,'wip',wip_account_id,\
         'labor',labor_account_id,'overhead',overhead_account_id,\
         'scrap',scrap_account_id)::text account_snapshot \
         FROM manufacturing_accounting_profiles WHERE company_id=$1 AND status='approved'",
    )
    .bind(company)
    .fetch_optional(&mut *c)
    .await?;
    row.map(|row| {
        Ok::<_, Error>(ApprovedProfile {
            id: row.try_get("id")?,
            chart_id: row.try_get("chart_id")?,
            inventory_account_id: row.try_get("inventory_account_id")?,
            wip_account_id: row.try_get("wip_account_id")?,
            labor_account_id: row.try_get("labor_account_id")?,
            overhead_account_id: row.try_get("overhead_account_id")?,
            scrap_account_id: row.try_get("scrap_account_id")?,
            version: row.try_get("version")?,
            currency: row.try_get("currency")?,
            account_snapshot: row.try_get("account_snapshot")?,
        })
    })
    .transpose()?
    .ok_or_else(|| {
        BusinessError::new(
            FailureKind::InvalidInput,
            "MANUFACTURING_ACCOUNTING_REQUIRED",
            "Finance must independently approve a production account map before materials or costs can be posted.",
        )
    })
    .map_err(Into::into)
}

async fn read_period(c: &mut PgConnection, company: &str, date: &str) -> Result<String, Error> {
    let periods: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' \
         AND start_date<=$2 AND end_date>=$2",
    )
    .bind(company)
    .bind(date)
    .fetch_all(&mut *c)
    .await?;
    if periods.len() != 1 {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "MANUFACTURING_PERIOD_REQUIRED",
            "Open a Finance period covering the production entry date.",
        )
        .into());
    }
    Ok(periods.into_iter().next().expect("one period"))
}

async fn functional_currency_guard(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    inventory_account_id: &str,
) -> Result<(), Error> {
    let matches: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_charts c \
         JOIN finance_accounts a ON a.chart_id=c.id AND a.company_id=c.company_id \
         WHERE c.id=$1 AND c.company_id=$2 AND c.base_currency='THB' \
         AND a.id=$3 AND a.currency=c.base_currency AND a.status='active')",
    )
    .bind(chart_id)
    .bind(company)
    .bind(inventory_account_id)
    .fetch_one(&mut *c)
    .await?;
    if !matches {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "MANUFACTURING_CURRENCY_ADAPTER",
            "The production accounting adapter requires a THB functional-currency chart.",
        )
        .into());
    }
    Ok(())
}

struct BoundJournal {
    actor: FinanceActor,
    draft: JournalDraft,
}

impl JournalAuthority for BoundJournal {
    type Error = PgTransactionError<JournalError>;

    async fn authorize(
        &mut self,
        actor: &FinanceActor,
        draft: &JournalDraft,
    ) -> Result<(), Self::Error> {
        let lines = draft.lines.len() == self.draft.lines.len()
            && draft.lines.iter().zip(&self.draft.lines).all(|(a, b)| {
                a.account_id == b.account_id
                    && a.debit == b.debit
                    && a.credit == b.credit
                    && a.description == b.description
                    && a.dimensions == b.dimensions
            });
        if actor != &self.actor
            || !lines
            || draft.chart_id != self.draft.chart_id
            || draft.period_id != self.draft.period_id
            || draft.entry_date != self.draft.entry_date
            || draft.currency != self.draft.currency
            || draft.fx_rate != self.draft.fx_rate
            || draft.memo != self.draft.memo
            || draft.source_type != self.draft.source_type
            || draft.source_id != self.draft.source_id
            || draft.is_opening
        {
            return Err(JournalError {
                kind: FailureKind::Forbidden,
                code: "MANUFACTURING_FINANCE_BINDING_REQUIRED",
                message: "Use the currently authorized production posting.".into(),
            }
            .into());
        }
        Ok(())
    }
}

fn journal_lines(
    profile: &ApprovedProfile,
    action: ManufacturingOrderAction,
    material: i64,
    total: i64,
) -> Vec<erpx_finance_server::public::JournalLineInput> {
    let mut lines = Vec::new();
    fn add(
        lines: &mut Vec<erpx_finance_server::public::JournalLineInput>,
        account: &str,
        debit: i64,
        credit: i64,
        description: &str,
    ) {
        if debit != 0 || credit != 0 {
            lines.push(erpx_finance_server::public::JournalLineInput {
                account_id: account.to_owned(),
                description: Some(description.to_owned()),
                debit: decimal_minor(debit),
                credit: decimal_minor(credit),
                dimensions: None,
            });
        }
    }
    match action {
        ManufacturingOrderAction::Issue => {
            add(
                &mut lines,
                &profile.wip_account_id,
                total,
                0,
                "Production work in progress",
            );
            add(
                &mut lines,
                &profile.inventory_account_id,
                0,
                material,
                "Materials issued from inventory",
            );
        }
        ManufacturingOrderAction::PassQc => {
            add(
                &mut lines,
                &profile.inventory_account_id,
                total,
                0,
                "Finished output capitalized",
            );
            add(
                &mut lines,
                &profile.wip_account_id,
                0,
                total,
                "WIP relieved at independent disposition",
            );
        }
        ManufacturingOrderAction::Scrap => {
            add(
                &mut lines,
                &profile.scrap_account_id,
                total,
                0,
                "Failed output written off",
            );
            add(
                &mut lines,
                &profile.wip_account_id,
                0,
                total,
                "WIP relieved at independent disposition",
            );
        }
        ManufacturingOrderAction::Cancel => {
            add(
                &mut lines,
                &profile.inventory_account_id,
                total,
                0,
                "Materials returned from cancelled run",
            );
            add(
                &mut lines,
                &profile.wip_account_id,
                0,
                material,
                "WIP relieved at cancelled run",
            );
        }
    }
    lines
}

struct OrderEffects<'a, C> {
    current: &'a AuthorizedWorkContext,
    company: &'a CompanyId,
    clock: &'a C,
    request: &'a WorkflowRequest,
    id: &'a str,
    action: ManufacturingOrderAction,
    input: &'a ManufacturingOrderInput,
    order: Option<OrderFacts>,
    lines: Vec<LineFacts>,
    issue_plan: Vec<IssueLinePlan>,
    returns: Vec<ReturnLinePlan>,
    lot_returns: Vec<LotReturnPlan>,
    profile: Option<ApprovedProfile>,
    entry_date: String,
    journal: Option<erpx_finance_server::public::JournalPreparation>,
    money: Vec<PreparedMoneySnapshot>,
    evidence: Option<erpx_files_server::public::business_evidence::PreparedBusinessEvidence>,
}

fn evidence_binding(
    input: &ManufacturingOrderInput,
    id: &str,
    key: &str,
) -> Option<BusinessEvidenceRequest> {
    if input.attachment_set_ids.is_empty() {
        return None;
    }
    Some(BusinessEvidenceRequest {
        attachment_set_ids: input.attachment_set_ids.clone(),
        target_types: vec!["production_run".into(), "manufacturing_order".into()],
        contexts: vec![evidence_context("qc_evidence", "action", Some("qc-review"))],
        target_id: id.to_owned(),
        expected_target_version: input.expected_version,
        command_id: key.to_owned(),
        binding_type: "manufacturing_pass-qc".into(),
        binding_id: format!("mfg-event-{key}"),
        linked_transit_id: None,
        linked_transit_version: None,
    })
}

impl<C: Clock + Sync> PgOwnerCommandEffects for OrderEffects<'_, C> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        HoldingWorkSourcePreparation::prepare(&OrderSources, c).await
    }

    async fn prepare(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let now = self.clock.now().get();
        let workspace = self.current.selection().workspace();
        let branch = workspace.branch_id.as_ref().map(|id| id.as_str());
        let order = read_order(c, self.company.as_str(), branch, self.id)
            .await?
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::NotFound,
                    "MANUFACTURING_ORDER_NOT_FOUND",
                    "Order not found.",
                )
            })?;
        if order.version != self.input.expected_version {
            return Err(conflict("CONFLICT", "Order changed. Reload and retry.").into());
        }
        let next = self.input.expected_version + 1;
        let lines = read_lines(c, &order.specification_id).await?;
        let entry_date = self.input.entry_date(now);
        let mut journal = None;
        match self.action {
            ManufacturingOrderAction::Scrap => {
                if order.status != "qc_failed" {
                    return Err(conflict(
                        "INVALID_MANUFACTURING_TRANSITION",
                        "Only independently failed output can be written off.",
                    )
                    .into());
                }
                let reporter: Option<String> = sqlx::query_scalar(
                    "SELECT actor_id FROM manufacturing_order_events \
                     WHERE order_id=$1 AND action='report' ORDER BY version DESC LIMIT 1",
                )
                .bind(self.id)
                .fetch_optional(&mut *c)
                .await?;
                if reporter.is_none()
                    || reporter.as_deref() == Some(self.current.user_id().as_str())
                {
                    return Err(conflict(
                        "CONFLICT",
                        "The reporter cannot approve failed output disposal.",
                    )
                    .into());
                }
                let total = order
                    .material_cost_minor
                    .checked_add(order.labor_cost_minor)
                    .and_then(|value| value.checked_add(order.overhead_cost_minor))
                    .ok_or_else(|| {
                        invalid(
                            "MONEY_OVERFLOW",
                            "Production costs exceed ledger precision.",
                        )
                    })?;
                let profile = read_approved_profile(c, self.company.as_str()).await?;
                functional_currency_guard(
                    c,
                    self.company.as_str(),
                    &profile.chart_id,
                    &profile.inventory_account_id,
                )
                .await?;
                let period = read_period(c, self.company.as_str(), &entry_date).await?;
                if total > 0 {
                    let lines = journal_lines(&profile, ManufacturingOrderAction::Scrap, 0, total);
                    journal = Some(
                        prepare_order_journal(
                            c,
                            &finance_actor(self.current),
                            self.clock,
                            self.request,
                            &entry_date,
                            &period,
                            &profile,
                            "scrap",
                            next,
                            lines,
                        )
                        .await?,
                    );
                    self.money.push(
                        prepare_money_snapshot(
                            c,
                            self.company,
                            MoneySnapshotInput {
                                source_type: "manufacturing_cost_movement".into(),
                                source_id: format!("mfg-movement-{}-0", self.request.key),
                                amount_kind: "abnormal_scrap".into(),
                                transaction_date: entry_date.clone(),
                                currency: profile.currency.clone(),
                                currency_scale: Some(2),
                                amount_units: total,
                            },
                            self.clock,
                        )
                        .await?,
                    );
                }
                let result = ManufacturingOrderResult {
                    id: order.id.clone(),
                    status: self.action.status().into(),
                    version: next,
                    journal_id: journal.as_ref().map(|plan| plan.journal_id().to_owned()),
                };
                self.order = Some(order);
                self.lines = lines;
                self.profile = Some(profile);
                self.entry_date = entry_date;
                self.journal = journal;
                let result = CommandJson::from_serializable(&result)?;
                Ok(WorkflowOutput {
                    version: next,
                    result,
                    event_scope: None,
                })
            }
            ManufacturingOrderAction::Cancel => {
                if !["planned", "reserved", "in_progress"].contains(&order.status.as_str()) {
                    return Err(conflict(
                        "INVALID_MANUFACTURING_TRANSITION",
                        "Only an unissued order or a released in-progress order can be cancelled.",
                    )
                    .into());
                }
                if order.status == "in_progress" {
                    if order.reported_output_milli.unwrap_or(0) != 0
                        || order.labor_cost_minor != 0
                        || order.overhead_cost_minor != 0
                    {
                        return Err(conflict(
                            "INVALID_MANUFACTURING_TRANSITION",
                            "Only a released order without reported output can be cancelled with materials returned.",
                        )
                        .into());
                    }
                    let returned: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM manufacturing_inventory_moves \
                         WHERE order_id=$1 AND phase='return')",
                    )
                    .bind(self.id)
                    .fetch_one(&mut *c)
                    .await?;
                    if returned {
                        return Err(conflict(
                            "MANUFACTURING_ORDER_CONTEXT_CHANGED",
                            "Issued material changed. Reload and retry.",
                        )
                        .into());
                    }
                    let rows = sqlx::query(
                        "SELECT product_id,quantity_milli,value_minor \
                         FROM manufacturing_inventory_moves \
                         WHERE order_id=$1 AND phase='issue' ORDER BY product_id",
                    )
                    .bind(self.id)
                    .fetch_all(&mut *c)
                    .await?;
                    let issue_moves: Vec<(String, i64, i64)> = rows
                        .into_iter()
                        .map(|row| {
                            Ok::<_, Error>((
                                row.try_get("product_id")?,
                                row.try_get("quantity_milli")?,
                                row.try_get("value_minor")?,
                            ))
                        })
                        .collect::<Result<_, _>>()?;
                    let returns = plan_cancel_return(&issue_moves, order.material_cost_minor)?;
                    let total: i64 = returns.iter().map(|line| line.value_minor).sum();
                    if let Some(capabilities) = cancel_reversal_capabilities(&order.status, total) {
                        let mode = manufacturing_purchase_mode()?;
                        if mode != PackageEnforcementMode::Disabled {
                            let catalogue = current_package_catalogue()?;
                            let mut reader = PgCompanyPurchaseReader::new(
                                self.current.holding_id().clone(),
                                self.company.clone(),
                                &mut *c,
                                &catalogue,
                            );
                            reader
                                .inspect(
                                    &PurchaseRequest {
                                        capabilities: capabilities
                                            .iter()
                                            .map(|capability| (*capability).to_owned())
                                            .collect(),
                                        purpose: CapabilityPurpose::SettleExisting,
                                        mode,
                                    },
                                    self.clock.now(),
                                )
                                .await?
                                .require_allowed()?;
                        }
                    }
                    let lot_rows = sqlx::query(
                        "SELECT product_id,lot_id,quantity_milli,value_minor \
                         FROM manufacturing_material_lot_issues WHERE order_id=$1 \
                         ORDER BY product_id,lot_id",
                    )
                    .bind(self.id)
                    .fetch_all(&mut *c)
                    .await?;
                    let lot_returns: Vec<LotReturnPlan> = lot_rows
                        .into_iter()
                        .map(|row| {
                            Ok::<_, Error>(LotReturnPlan {
                                product_id: row.try_get("product_id")?,
                                lot_id: row.try_get("lot_id")?,
                                quantity_milli: row.try_get("quantity_milli")?,
                                value_minor: row.try_get("value_minor")?,
                            })
                        })
                        .collect::<Result<_, _>>()?;
                    for lot_return in &lot_returns {
                        let returnable: bool = sqlx::query_scalar(
                            "SELECT EXISTS(SELECT 1 FROM inventory_lots \
                             WHERE id=$1 AND status IN ('active', 'depleted'))",
                        )
                        .bind(&lot_return.lot_id)
                        .fetch_one(&mut *c)
                        .await?;
                        if !returnable {
                            return Err(conflict(
                                "MANUFACTURING_ORDER_CONTEXT_CHANGED",
                                "Issued material changed. Reload and retry.",
                            )
                            .into());
                        }
                    }
                    if total > 0 {
                        let profile = read_approved_profile(c, self.company.as_str()).await?;
                        functional_currency_guard(
                            c,
                            self.company.as_str(),
                            &profile.chart_id,
                            &profile.inventory_account_id,
                        )
                        .await?;
                        let period = read_period(c, self.company.as_str(), &entry_date).await?;
                        let lines =
                            journal_lines(&profile, ManufacturingOrderAction::Cancel, total, total);
                        journal = Some(
                            prepare_order_journal(
                                c,
                                &finance_actor(self.current),
                                self.clock,
                                self.request,
                                &entry_date,
                                &period,
                                &profile,
                                "cancel",
                                next,
                                lines,
                            )
                            .await?,
                        );
                        self.money.push(
                            prepare_money_snapshot(
                                c,
                                self.company,
                                MoneySnapshotInput {
                                    source_type: "manufacturing_cost_movement".into(),
                                    source_id: format!("mfg-movement-{}-0", self.request.key),
                                    amount_kind: "material_return".into(),
                                    transaction_date: entry_date.clone(),
                                    currency: profile.currency.clone(),
                                    currency_scale: Some(2),
                                    amount_units: total,
                                },
                                self.clock,
                            )
                            .await?,
                        );
                        self.profile = Some(profile);
                    }
                    self.returns = returns;
                    self.lot_returns = lot_returns;
                }
                let result = ManufacturingOrderResult {
                    id: order.id.clone(),
                    status: self.action.status().into(),
                    version: next,
                    journal_id: journal.as_ref().map(|plan| plan.journal_id().to_owned()),
                };
                self.order = Some(order);
                self.lines = lines;
                self.entry_date = entry_date;
                self.journal = journal;
                let result = CommandJson::from_serializable(&result)?;
                Ok(WorkflowOutput {
                    version: next,
                    result,
                    event_scope: None,
                })
            }
            ManufacturingOrderAction::Issue => {
                if order.status != "reserved" {
                    return Err(conflict(
                        "INVALID_MANUFACTURING_TRANSITION",
                        "Issue a reserved order.",
                    )
                    .into());
                }
                let allocations = self.input.material_allocations()?;
                let mut plan = Vec::with_capacity(lines.len());
                let mut material = 0_i64;
                for line in &lines {
                    let reservation = sqlx::query(
                        "SELECT id,quantity_milli,consumed_milli,released_milli,expires_at \
                         FROM manufacturing_material_reservations \
                         WHERE order_id=$1 AND product_id=$2 FOR UPDATE",
                    )
                    .bind(self.id)
                    .bind(&line.product_id)
                    .fetch_optional(&mut *c)
                    .await?
                    .ok_or_else(|| {
                        conflict(
                            "MATERIAL_RESERVATION_REQUIRED",
                            "Material reservation is missing.",
                        )
                    })?;
                    let reserved: i64 = reservation.try_get("quantity_milli")?;
                    let consumed: i64 = reservation.try_get("consumed_milli")?;
                    let released: i64 = reservation.try_get("released_milli")?;
                    let expires_at: i64 = reservation.try_get("expires_at")?;
                    if consumed != 0 || released != 0 || expires_at <= now {
                        return Err(conflict(
                            "MATERIAL_RESERVATION_REQUIRED",
                            "The material reservation is no longer current.",
                        )
                        .into());
                    }
                    let stock = sqlx::query(
                        "SELECT quantity_milli,value_minor,version FROM commerce_stock \
                         WHERE warehouse_id=$1 AND product_id=$2 FOR UPDATE",
                    )
                    .bind(&order.warehouse_id)
                    .bind(&line.product_id)
                    .fetch_optional(&mut *c)
                    .await?
                    .ok_or_else(|| {
                        conflict(
                            "MATERIAL_RESERVATION_REQUIRED",
                            "Material stock is missing.",
                        )
                    })?;
                    let stock_quantity: i64 = stock.try_get("quantity_milli")?;
                    let stock_value: i64 = stock.try_get("value_minor")?;
                    let stock_version: i64 = stock.try_get("version")?;
                    if stock_quantity < reserved || stock_value < 0 {
                        return Err(conflict(
                            "MATERIAL_RESERVATION_REQUIRED",
                            "Material stock is insufficient.",
                        )
                        .into());
                    }
                    let tracking_mode =
                        TrackingMode::parse(&line.tracking_mode).ok_or_else(|| {
                            invalid(
                                "MANUFACTURING_TRACKING_MODE",
                                "Use a supported inventory tracking mode.",
                            )
                        })?;
                    let line_allocations: Vec<MaterialAllocation> = allocations
                        .iter()
                        .filter(|allocation| allocation.product_id == line.product_id)
                        .cloned()
                        .collect();
                    let mut lots = PgManufacturingLots::new(&mut *c);
                    let facts = {
                        let mut values = Vec::with_capacity(line_allocations.len());
                        for allocation in &line_allocations {
                            values.push(
                                erpx_manufacturing_server::public::lots::ManufacturingLotRepository::material_lot(
                                    &mut lots,
                                    self.company.as_str(),
                                    &line.product_id,
                                    &order.warehouse_id,
                                    &allocation.lot_id,
                                )
                                .await?,
                            );
                        }
                        values
                    };
                    let planned = plan_material_lots(
                        tracking_mode,
                        reserved,
                        &entry_date,
                        &line_allocations,
                        &facts,
                    )?;
                    let value = match &planned {
                        Some(planned) => planned.value_minor,
                        None => scaled_amount(stock_value, reserved, stock_quantity).ok_or_else(
                            || {
                                invalid(
                                    "MONEY_OVERFLOW",
                                    "Material value exceeds ledger precision.",
                                )
                            },
                        )?,
                    };
                    if value < 0 || value > stock_value {
                        return Err(conflict(
                            "MATERIAL_RESERVATION_REQUIRED",
                            "Material value is unavailable.",
                        )
                        .into());
                    }
                    material = material.checked_add(value).ok_or_else(|| {
                        invalid(
                            "MONEY_OVERFLOW",
                            "Production costs exceed ledger precision.",
                        )
                    })?;
                    plan.push(IssueLinePlan {
                        product_id: line.product_id.clone(),
                        reservation_id: reservation.try_get("id")?,
                        amount_milli: reserved,
                        stock_version,
                        value_minor: value,
                    });
                }
                let profile = read_approved_profile(c, self.company.as_str()).await?;
                functional_currency_guard(
                    c,
                    self.company.as_str(),
                    &profile.chart_id,
                    &profile.inventory_account_id,
                )
                .await?;
                let period = read_period(c, self.company.as_str(), &entry_date).await?;
                let total = material;
                if total > 0 {
                    let lines =
                        journal_lines(&profile, ManufacturingOrderAction::Issue, material, total);
                    journal = Some(
                        prepare_order_journal(
                            c,
                            &finance_actor(self.current),
                            self.clock,
                            self.request,
                            &entry_date,
                            &period,
                            &profile,
                            "issue",
                            next,
                            lines,
                        )
                        .await?,
                    );
                    self.money.push(
                        prepare_money_snapshot(
                            c,
                            self.company,
                            MoneySnapshotInput {
                                source_type: "manufacturing_cost_movement".into(),
                                source_id: format!("mfg-movement-{}-0", self.request.key),
                                amount_kind: "material_issue".into(),
                                transaction_date: entry_date.clone(),
                                currency: profile.currency.clone(),
                                currency_scale: Some(2),
                                amount_units: material,
                            },
                            self.clock,
                        )
                        .await?,
                    );
                }
                self.issue_plan = plan;
                let result = ManufacturingOrderResult {
                    id: order.id.clone(),
                    status: self.action.status().into(),
                    version: next,
                    journal_id: journal.as_ref().map(|plan| plan.journal_id().to_owned()),
                };
                self.order = Some(order);
                self.lines = lines;
                self.profile = Some(profile);
                self.entry_date = entry_date;
                self.journal = journal;
                let result = CommandJson::from_serializable(&result)?;
                Ok(WorkflowOutput {
                    version: next,
                    result,
                    event_scope: None,
                })
            }
            ManufacturingOrderAction::PassQc => {
                if order.status != "awaiting_qc" {
                    return Err(conflict(
                        "INVALID_MANUFACTURING_TRANSITION",
                        "QC reviews reported output.",
                    )
                    .into());
                }
                let reporter: Option<String> = sqlx::query_scalar(
                    "SELECT actor_id FROM manufacturing_order_events \
                     WHERE order_id=$1 AND action='report' ORDER BY version DESC LIMIT 1",
                )
                .bind(self.id)
                .fetch_optional(&mut *c)
                .await?;
                if reporter.as_deref() == Some(self.current.user_id().as_str()) {
                    return Err(conflict(
                        "CONFLICT",
                        "QC must be independent from output reporting.",
                    )
                    .into());
                }
                let output = order.reported_output_milli.unwrap_or(0);
                if output <= 0 {
                    return Err(conflict(
                        "INVALID_MANUFACTURING_TRANSITION",
                        "Report positive output before QC.",
                    )
                    .into());
                }
                let total = order
                    .material_cost_minor
                    .checked_add(order.labor_cost_minor)
                    .and_then(|value| value.checked_add(order.overhead_cost_minor))
                    .ok_or_else(|| {
                        invalid(
                            "MONEY_OVERFLOW",
                            "Production costs exceed ledger precision.",
                        )
                    })?;
                let tracking_mode =
                    TrackingMode::parse(&order.output_tracking_mode).ok_or_else(|| {
                        invalid(
                            "MANUFACTURING_TRACKING_MODE",
                            "Use a supported inventory tracking mode.",
                        )
                    })?;
                let allocations = self.input.output_allocations()?;
                let output_input = OutputLotInput {
                    key: self.request.key.as_str(),
                    order_id: self.id,
                    order_version: next,
                    tracking_mode,
                    output_milli: output,
                    total_minor: total,
                    entry_date: entry_date.as_str(),
                };
                if tracking_mode == TrackingMode::None {
                    plan_output_lots(&output_input, &allocations, &[])?;
                } else {
                    let mut lots = PgManufacturingLots::new(&mut *c);
                    let issues = erpx_manufacturing_server::public::lots::ManufacturingLotRepository::material_lot_issues(
                        &mut lots,
                        self.id,
                    )
                    .await?;
                    plan_output_lots(&output_input, &allocations, &issues)?;
                }
                let profile = read_approved_profile(c, self.company.as_str()).await?;
                functional_currency_guard(
                    c,
                    self.company.as_str(),
                    &profile.chart_id,
                    &profile.inventory_account_id,
                )
                .await?;
                let period = read_period(c, self.company.as_str(), &entry_date).await?;
                if total > 0 {
                    let lines = journal_lines(&profile, ManufacturingOrderAction::PassQc, 0, total);
                    journal = Some(
                        prepare_order_journal(
                            c,
                            &finance_actor(self.current),
                            self.clock,
                            self.request,
                            &entry_date,
                            &period,
                            &profile,
                            "output",
                            next,
                            lines,
                        )
                        .await?,
                    );
                    self.money.push(
                        prepare_money_snapshot(
                            c,
                            self.company,
                            MoneySnapshotInput {
                                source_type: "manufacturing_cost_movement".into(),
                                source_id: format!("mfg-movement-{}-0", self.request.key),
                                amount_kind: "output".into(),
                                transaction_date: entry_date.clone(),
                                currency: profile.currency.clone(),
                                currency_scale: Some(2),
                                amount_units: total,
                            },
                            self.clock,
                        )
                        .await?,
                    );
                }
                if let Some(binding) =
                    evidence_binding(self.input, self.id, self.request.key.as_str())
                {
                    let mut files = PgBusinessEvidenceFiles::new(
                        c,
                        self.company.clone(),
                        self.current.user_id().as_str().to_owned(),
                        branch.map(str::to_owned),
                        None,
                        vec![policy_fact("production_run", "qc_evidence", &["action"], 1)],
                        erpx_platform_shared_server::public::TimestampMillis::new(now),
                    );
                    self.evidence = prepare_business_evidence(&mut files, binding).await?;
                }
                let result = ManufacturingOrderResult {
                    id: order.id.clone(),
                    status: self.action.status().into(),
                    version: next,
                    journal_id: journal.as_ref().map(|plan| plan.journal_id().to_owned()),
                };
                self.order = Some(order);
                self.lines = lines;
                self.profile = Some(profile);
                self.entry_date = entry_date;
                self.journal = journal;
                let result = CommandJson::from_serializable(&result)?;
                Ok(WorkflowOutput {
                    version: next,
                    result,
                    event_scope: None,
                })
            }
        }
    }

    async fn apply(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let now = self.clock.now().get();
        let actor = self.current.user_id().as_str().to_owned();
        let order = self.order.take().ok_or_else(|| {
            conflict(
                "MANUFACTURING_ORDER_CONTEXT_CHANGED",
                "Reload the order before retrying.",
            )
        })?;
        let next = self.input.expected_version + 1;
        let status = self.action.status();
        match self.action {
            // Scrap writes off already-issued material; the reservation was
            // consumed by Issue. It only releases Planning capacity below.
            ManufacturingOrderAction::Scrap => {}
            ManufacturingOrderAction::Cancel => {
                if order.status == "in_progress" {
                    for (index, line) in self.returns.iter().enumerate() {
                        sqlx::query(
                            "INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,\
                             value_minor,version) VALUES($1,$2,$3,$4,1) \
                             ON CONFLICT(warehouse_id,product_id) DO UPDATE SET \
                             quantity_milli=commerce_stock.quantity_milli+excluded.quantity_milli,\
                             value_minor=commerce_stock.value_minor+excluded.value_minor,\
                             version=commerce_stock.version+1",
                        )
                        .bind(&order.warehouse_id)
                        .bind(&line.product_id)
                        .bind(line.quantity_milli)
                        .bind(line.value_minor)
                        .execute(&mut *c)
                        .await?;
                        sqlx::query(
                            "INSERT INTO manufacturing_inventory_moves(id,order_id,warehouse_id,\
                             product_id,phase,source_order_version,quantity_milli,value_minor,\
                             movement_date,created_by,created_at) \
                             VALUES($1,$2,$3,$4,'return',$5,$6,$7,$8,$9,$10)",
                        )
                        .bind(format!("mfg-stock-return-{}-{index}", self.request.key))
                        .bind(self.id)
                        .bind(&order.warehouse_id)
                        .bind(&line.product_id)
                        .bind(next)
                        .bind(line.quantity_milli)
                        .bind(line.value_minor)
                        .bind(&self.entry_date)
                        .bind(&actor)
                        .bind(now)
                        .execute(&mut *c)
                        .await?;
                    }
                    for line in &self.lot_returns {
                        let balance = sqlx::query(
                            "UPDATE inventory_lot_balances SET \
                             quantity_milli=quantity_milli+$1,value_minor=value_minor+$2,\
                             version=version+1 WHERE lot_id=$3 AND warehouse_id=$4",
                        )
                        .bind(line.quantity_milli)
                        .bind(line.value_minor)
                        .bind(&line.lot_id)
                        .bind(&order.warehouse_id)
                        .execute(&mut *c)
                        .await?;
                        if balance.rows_affected() != 1 {
                            return Err(conflict(
                                "MANUFACTURING_ORDER_CONTEXT_CHANGED",
                                "Issued material changed. Reload and retry.",
                            )
                            .into());
                        }
                        sqlx::query(
                            "UPDATE inventory_lots SET status='active' \
                             WHERE id=$1 AND status='depleted'",
                        )
                        .bind(&line.lot_id)
                        .execute(&mut *c)
                        .await?;
                        sqlx::query(
                            "INSERT INTO inventory_lot_moves(id,lot_id,warehouse_id,source_type,\
                             source_id,quantity_milli,value_minor,movement_date,created_by,created_at) \
                             VALUES($1,$2,$3,'manufacturing_return',$4,$5,$6,$7,$8,$9)",
                        )
                        .bind(format!("mfg-lot-return-{}-{}", self.request.key, line.lot_id))
                        .bind(&line.lot_id)
                        .bind(&order.warehouse_id)
                        .bind(format!("{}:v{}:{}", self.id, next, line.product_id))
                        .bind(line.quantity_milli)
                        .bind(line.value_minor)
                        .bind(&self.entry_date)
                        .bind(&actor)
                        .bind(now)
                        .execute(&mut *c)
                        .await?;
                    }
                    let returned_total: i64 =
                        self.returns.iter().map(|line| line.value_minor).sum();
                    sqlx::query(
                        "UPDATE manufacturing_orders SET \
                         material_cost_minor=material_cost_minor-$1 WHERE id=$2",
                    )
                    .bind(returned_total)
                    .bind(self.id)
                    .execute(&mut *c)
                    .await?;
                }
                let released = sqlx::query(
                    "UPDATE manufacturing_material_reservations \
                     SET released_milli=quantity_milli-consumed_milli \
                     WHERE order_id=$1 AND released_milli<>(quantity_milli-consumed_milli)",
                )
                .bind(self.id)
                .execute(&mut *c)
                .await?;
                if order.status == "reserved" && released.rows_affected() == 0 {
                    return Err(conflict(
                        "MATERIAL_RESERVATION_REQUIRED",
                        "The material reservation changed. Reload and retry.",
                    )
                    .into());
                }
            }
            ManufacturingOrderAction::Issue => {
                let mut material = 0_i64;
                for (index, line) in self.issue_plan.iter().enumerate() {
                    let reservation = sqlx::query(
                        "UPDATE manufacturing_material_reservations \
                         SET consumed_milli=quantity_milli \
                         WHERE id=$1 AND consumed_milli=0 AND released_milli=0 AND expires_at>$2",
                    )
                    .bind(&line.reservation_id)
                    .bind(now)
                    .execute(&mut *c)
                    .await?;
                    if reservation.rows_affected() != 1 {
                        return Err(conflict(
                            "MATERIAL_RESERVATION_REQUIRED",
                            "The material reservation changed. Reload and retry.",
                        )
                        .into());
                    }
                    let current_version: Option<i64> = sqlx::query_scalar(
                        "SELECT version FROM commerce_stock \
                         WHERE warehouse_id=$1 AND product_id=$2 FOR UPDATE",
                    )
                    .bind(&order.warehouse_id)
                    .bind(&line.product_id)
                    .fetch_optional(&mut *c)
                    .await?;
                    let stock_version = current_version
                        .and_then(|version| issue_stock_version(line.stock_version, version))
                        .ok_or_else(|| {
                            conflict(
                                "MATERIAL_RESERVATION_REQUIRED",
                                "Material stock changed. Reload and retry.",
                            )
                        })?;
                    let stock = sqlx::query(
                        "UPDATE commerce_stock SET quantity_milli=quantity_milli-$1,\
                         value_minor=value_minor-$2,version=version+1 \
                         WHERE warehouse_id=$3 AND product_id=$4 AND version=$5 \
                         AND quantity_milli>=$1 AND value_minor>=$2",
                    )
                    .bind(line.amount_milli)
                    .bind(line.value_minor)
                    .bind(&order.warehouse_id)
                    .bind(&line.product_id)
                    .bind(stock_version)
                    .execute(&mut *c)
                    .await?;
                    if stock.rows_affected() != 1 {
                        return Err(conflict(
                            "MATERIAL_RESERVATION_REQUIRED",
                            "Material stock changed. Reload and retry.",
                        )
                        .into());
                    }
                    sqlx::query(
                        "INSERT INTO manufacturing_inventory_moves(id,order_id,warehouse_id,\
                         product_id,phase,source_order_version,quantity_milli,value_minor,\
                         movement_date,created_by,created_at) \
                         VALUES($1,$2,$3,$4,'issue',$5,$6,$7,$8,$9,$10)",
                    )
                    .bind(format!("mfg-stock-{}-{index}", self.request.key))
                    .bind(self.id)
                    .bind(&order.warehouse_id)
                    .bind(&line.product_id)
                    .bind(next)
                    .bind(-line.amount_milli)
                    .bind(-line.value_minor)
                    .bind(&self.entry_date)
                    .bind(&actor)
                    .bind(now)
                    .execute(&mut *c)
                    .await?;
                    let tracking_mode = {
                        let line = self.lines.get(index).ok_or_else(|| {
                            conflict(
                                "MANUFACTURING_ORDER_CONTEXT_CHANGED",
                                "Reload the order before retrying.",
                            )
                        })?;
                        TrackingMode::parse(&line.tracking_mode).ok_or_else(|| {
                            invalid(
                                "MANUFACTURING_TRACKING_MODE",
                                "Use a supported inventory tracking mode.",
                            )
                        })?
                    };
                    let request = MaterialLotRequest {
                        tracking_mode,
                        required_milli: line.amount_milli,
                        allocations: self
                            .input
                            .material_lot_allocations
                            .iter()
                            .filter(|allocation| allocation.product_id == line.product_id)
                            .map(|allocation| {
                                erpx_manufacturing_server::public::lots::parse_material_allocation(
                                    &allocation.product_id,
                                    &allocation.lot_id,
                                    &allocation.quantity,
                                    allocation.balance_version,
                                )
                                .ok_or_else(|| {
                                    invalid(
                                        "MANUFACTURING_LOT_INVALID",
                                        "Select current material lots and quantities.",
                                    )
                                })
                            })
                            .collect::<Result<Vec<_>, _>>()?,
                    };
                    let posting = {
                        let mut lots = PgManufacturingLots::new(&mut *c);
                        post_material_lots(
                            &mut lots,
                            LotPosting {
                                key: self.request.key.as_str(),
                                order_id: self.id,
                                order_version: next,
                                warehouse_id: &order.warehouse_id,
                                product_id: &line.product_id,
                                entry_date: &self.entry_date,
                                company_id: self.company.as_str(),
                                user_id: &actor,
                                now,
                            },
                            request,
                        )
                        .await?
                    };
                    if let Some(posting) = posting
                        && posting.value_minor != line.value_minor
                    {
                        return Err(conflict(
                            "MANUFACTURING_ORDER_CONTEXT_CHANGED",
                            "The material lot value changed. Reload and retry.",
                        )
                        .into());
                    }
                    material = material.checked_add(line.value_minor).ok_or_else(|| {
                        invalid(
                            "MONEY_OVERFLOW",
                            "Production costs exceed ledger precision.",
                        )
                    })?;
                }
                sqlx::query("UPDATE manufacturing_orders SET material_cost_minor=$1 WHERE id=$2")
                    .bind(material)
                    .bind(self.id)
                    .execute(&mut *c)
                    .await?;
            }
            ManufacturingOrderAction::PassQc => {
                let output = order.reported_output_milli.unwrap_or(0);
                let total = order
                    .material_cost_minor
                    .checked_add(order.labor_cost_minor)
                    .and_then(|value| value.checked_add(order.overhead_cost_minor))
                    .ok_or_else(|| {
                        invalid(
                            "MONEY_OVERFLOW",
                            "Production costs exceed ledger precision.",
                        )
                    })?;
                sqlx::query(
                    "INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,\
                     value_minor,version) VALUES($1,$2,$3,$4,1) \
                     ON CONFLICT(warehouse_id,product_id) DO UPDATE SET \
                     quantity_milli=commerce_stock.quantity_milli+excluded.quantity_milli,\
                     value_minor=commerce_stock.value_minor+excluded.value_minor,\
                     version=commerce_stock.version+1",
                )
                .bind(&order.warehouse_id)
                .bind(&order.output_product_id)
                .bind(output)
                .bind(total)
                .execute(&mut *c)
                .await?;
                let backdated: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM inventory_ledger WHERE warehouse_id=$1 \
                     AND product_id=$2 AND movement_date>$3)",
                )
                .bind(&order.warehouse_id)
                .bind(&order.output_product_id)
                .bind(&self.entry_date)
                .fetch_one(&mut *c)
                .await?;
                if backdated {
                    return Err(conflict(
                        "MANUFACTURING_OUTPUT_DATE",
                        "Record output on or after its latest movement date.",
                    )
                    .into());
                }
                sqlx::query(
                    "INSERT INTO manufacturing_inventory_moves(id,order_id,warehouse_id,\
                     product_id,phase,source_order_version,quantity_milli,value_minor,\
                     movement_date,created_by,created_at) \
                     VALUES($1,$2,$3,$4,'output',$5,$6,$7,$8,$9,$10)",
                )
                .bind(format!("mfg-stock-{}", self.request.key))
                .bind(self.id)
                .bind(&order.warehouse_id)
                .bind(&order.output_product_id)
                .bind(next)
                .bind(output)
                .bind(total)
                .bind(&self.entry_date)
                .bind(&actor)
                .bind(now)
                .execute(&mut *c)
                .await?;
                let tracking_mode =
                    TrackingMode::parse(&order.output_tracking_mode).ok_or_else(|| {
                        invalid(
                            "MANUFACTURING_TRACKING_MODE",
                            "Use a supported inventory tracking mode.",
                        )
                    })?;
                let posting = {
                    let mut lots = PgManufacturingLots::new(&mut *c);
                    post_output_lots(
                        &mut lots,
                        LotPosting {
                            key: self.request.key.as_str(),
                            order_id: self.id,
                            order_version: next,
                            warehouse_id: &order.warehouse_id,
                            product_id: &order.output_product_id,
                            entry_date: &self.entry_date,
                            company_id: self.company.as_str(),
                            user_id: &actor,
                            now,
                        },
                        OutputLotRequest {
                            tracking_mode,
                            output_milli: output,
                            total_minor: total,
                            allocations: self.input.output_allocations()?,
                        },
                    )
                    .await?
                };
                sqlx::query(
                    "INSERT INTO manufacturing_cost_snapshots(id,order_id,source_order_version,\
                     material_minor,labor_minor,overhead_minor,total_minor,\
                     output_quantity_milli,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
                )
                .bind(format!("mfg-cost-{}", self.request.key))
                .bind(self.id)
                .bind(next)
                .bind(order.material_cost_minor)
                .bind(order.labor_cost_minor)
                .bind(order.overhead_cost_minor)
                .bind(total)
                .bind(output)
                .bind(now)
                .execute(&mut *c)
                .await?;
                if posting.as_ref().is_some_and(|posting| posting.lots == 0) {
                    return Err(conflict(
                        "MANUFACTURING_ORDER_CONTEXT_CHANGED",
                        "Output lots changed. Reload and retry.",
                    )
                    .into());
                }
                let factor = if order.batch_quantity_milli > 0 {
                    order.planned_quantity_milli as f64 / order.batch_quantity_milli as f64
                } else {
                    0.0
                };
                for (index, line) in self.lines.iter().enumerate() {
                    let input_quantity =
                        ((line.quantity_milli as f64 * factor).ceil() as i64).max(0);
                    sqlx::query(
                        "INSERT INTO manufacturing_genealogy(id,order_id,input_product_id,\
                         output_product_id,input_quantity_milli,output_quantity_milli,\
                         source_order_version,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
                    )
                    .bind(format!("mfg-genealogy-{}-{index}", self.request.key))
                    .bind(self.id)
                    .bind(&line.product_id)
                    .bind(&order.output_product_id)
                    .bind(input_quantity)
                    .bind(output)
                    .bind(next)
                    .bind(now)
                    .execute(&mut *c)
                    .await?;
                }
            }
        }
        let (phase, amount, quantity) = match self.action {
            ManufacturingOrderAction::Cancel => {
                let returned: i64 = self.returns.iter().map(|line| line.value_minor).sum();
                ("cancel", returned, 0_i64)
            }
            ManufacturingOrderAction::Scrap => (
                "scrap",
                order
                    .material_cost_minor
                    .saturating_add(order.labor_cost_minor)
                    .saturating_add(order.overhead_cost_minor),
                0_i64,
            ),
            ManufacturingOrderAction::Issue => {
                let material = self
                    .issue_plan
                    .iter()
                    .map(|line| line.value_minor)
                    .sum::<i64>();
                ("issue", material, 0_i64)
            }
            ManufacturingOrderAction::PassQc => (
                "output",
                order
                    .material_cost_minor
                    .saturating_add(order.labor_cost_minor)
                    .saturating_add(order.overhead_cost_minor),
                order.reported_output_milli.unwrap_or(0),
            ),
        };
        let profile = self.profile.as_ref();
        persist_journal_and_posting(
            c,
            self.current.holding_id(),
            self.company,
            self.journal.take(),
            profile,
            phase,
            amount,
            quantity,
            next,
            self.request.key.as_str(),
            self.id,
            &self.entry_date,
            &actor,
            now,
        )
        .await?;
        for snapshot in self.money.drain(..) {
            snapshot.persist(&mut *c).await?;
        }
        let transition = sqlx::query(
            "UPDATE manufacturing_orders SET status=$1,version=version+1,updated_at=$2 \
             WHERE id=$3 AND version=$4 AND status=$5",
        )
        .bind(status)
        .bind(now)
        .bind(self.id)
        .bind(self.input.expected_version)
        .bind(&order.status)
        .execute(&mut *c)
        .await?;
        if transition.rows_affected() != 1 {
            return Err(conflict("CONFLICT", "Order changed. Reload and retry.").into());
        }
        if matches!(
            self.action,
            ManufacturingOrderAction::PassQc
                | ManufacturingOrderAction::Cancel
                | ManufacturingOrderAction::Scrap
        ) {
            sqlx::query(
                "UPDATE planning_resource_allocations SET released_at=$1 WHERE scenario_id=\
                 (SELECT r.scenario_id FROM planning_recommendations r \
                  JOIN manufacturing_orders o ON o.recommendation_id=r.id WHERE o.id=$2) \
                 AND released_at IS NULL",
            )
            .bind(now)
            .bind(self.id)
            .execute(&mut *c)
            .await?;
        }
        sqlx::query(
            "INSERT INTO manufacturing_order_events(id,order_id,version,action,actor_id,\
             reason,status,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)",
        )
        .bind(format!("mfg-event-{}", self.request.key))
        .bind(self.id)
        .bind(next)
        .bind(self.action.as_str())
        .bind(&actor)
        .bind(self.input.reason.as_deref().unwrap_or("").trim())
        .bind(status)
        .bind(self.request.input.as_str())
        .bind(now)
        .execute(&mut *c)
        .await?;
        Ok(())
    }

    async fn retain(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *c)
            .await?;
        if let Some(evidence) = &self.evidence {
            let mut files = PgBusinessEvidenceFiles::new(
                c,
                self.company.clone(),
                self.current.user_id().as_str().to_owned(),
                self.current
                    .selection()
                    .workspace()
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                None,
                vec![],
                self.clock.now(),
            );
            files.require_current(evidence).await?;
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
async fn persist_journal_and_posting(
    c: &mut PgConnection,
    holding_id: &HoldingId,
    company: &CompanyId,
    journal: Option<erpx_finance_server::public::JournalPreparation>,
    profile: Option<&ApprovedProfile>,
    phase: &str,
    amount: i64,
    quantity: i64,
    next: i64,
    key: &str,
    order_id: &str,
    entry_date: &str,
    actor: &str,
    now: i64,
) -> Result<(), Error> {
    if let Some(journal) = &journal {
        PgJournalStore::new(holding_id.clone(), company.clone(), c)
            .persist(journal)
            .await
            .map_err(journal_error)?;
    }
    if amount > 0 {
        let profile = profile.ok_or_else(|| {
            conflict(
                "MANUFACTURING_ACCOUNTING_REQUIRED",
                "Finance must approve the production account map.",
            )
        })?;
        let journal_id = journal.as_ref().map(|plan| plan.journal_id()).ok_or_else(|| {
            conflict(
                "MANUFACTURING_FINANCE_BINDING_REQUIRED",
                "The production Finance posting is unavailable.",
            )
        })?;
        sqlx::query(
            "INSERT INTO manufacturing_order_postings(id,company_id,order_id,\
             source_order_version,phase,profile_id,profile_version,journal_id,currency,\
             amount_minor,account_snapshot_json,created_by,created_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)",
        )
        .bind(format!("mfg-posting-{key}"))
        .bind(company.as_str())
        .bind(order_id)
        .bind(next)
        .bind(phase)
        .bind(&profile.id)
        .bind(profile.version)
        .bind(journal_id)
        .bind(&profile.currency)
        .bind(amount)
        .bind(&profile.account_snapshot)
        .bind(actor)
        .bind(now)
        .execute(&mut *c)
        .await
        .map_err(|error| {
            tracing::error!(
                order_id,
                phase,
                sqlstate = ?error
                    .as_database_error()
                    .and_then(|db| db.code()),
                error = %error,
                "production posting insert failed"
            );
            conflict(
                "MANUFACTURING_FINANCE_BINDING_REQUIRED",
                "The production posting could not be recorded.",
            )
        })?;
        let movement_kind = match phase {
            "issue" => "material_issue",
            "cancel" => "material_return",
            "scrap" => "abnormal_scrap",
            other => other,
        };
        sqlx::query(
            "INSERT INTO manufacturing_cost_movements(id,company_id,order_id,\
             movement_kind,quantity_milli,amount_minor,journal_id,source_type,\
             source_id,occurred_on,version,created_by,created_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,'production_event',$8,$9,1,$10,$11)",
        )
        .bind(format!("mfg-movement-{key}-0"))
        .bind(company.as_str())
        .bind(order_id)
        .bind(movement_kind)
        .bind(quantity)
        .bind(amount)
        .bind(journal_id)
        .bind(format!("mfg-event-{key}"))
        .bind(entry_date)
        .bind(actor)
        .bind(now)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn prepare_order_journal<C: Clock + Sync>(
    c: &mut PgConnection,
    actor: &FinanceActor,
    clock: &C,
    request: &WorkflowRequest,
    entry_date: &str,
    period_id: &str,
    profile: &ApprovedProfile,
    phase: &str,
    order_version: i64,
    lines: Vec<erpx_finance_server::public::JournalLineInput>,
) -> Result<erpx_finance_server::public::JournalPreparation, Error> {
    let actor = actor.clone();
    let draft = JournalDraft {
        chart_id: profile.chart_id.clone(),
        period_id: period_id.to_owned(),
        entry_date: entry_date.to_owned(),
        currency: profile.currency.clone(),
        fx_rate: None,
        is_opening: false,
        memo: format!(
            "Production {phase} · {} v{order_version}",
            request.record_id
        ),
        source_type: format!("manufacturing_{phase}"),
        source_id: Some(request.record_id.clone()),
        lines,
    };
    let mut bound = BoundJournal {
        actor: actor.clone(),
        draft: draft.clone(),
    };
    let rules = embedded_currency_rules().map_err(|_| {
        conflict(
            "MANUFACTURING_FINANCE_BINDING_REQUIRED",
            "The production Finance posting is unavailable.",
        )
    })?;
    let collation = FinanceCollation::english().map_err(|_| {
        conflict(
            "MANUFACTURING_FINANCE_BINDING_REQUIRED",
            "The production Finance posting is unavailable.",
        )
    })?;
    let mut ports = PgJournalPreparation::new(c, &actor, &mut bound, clock, &rules, &collation)
        .map_err(journal_error)?;
    prepare_journal(
        &mut ports,
        &actor,
        &draft,
        &CommandKey::new(request.key.clone())?,
        JournalStatus::Posted,
    )
    .await
    .map_err(journal_error)
}

struct ReportPostingClock(Arc<dyn Clock + Send + Sync>);

impl Clock for ReportPostingClock {
    fn now(&self) -> TimestampMillis {
        self.0.now()
    }
}

fn report_journal_lines(
    profile: &ApprovedProfile,
    labor: i64,
    overhead: i64,
    total: i64,
) -> Vec<erpx_finance_server::public::JournalLineInput> {
    let mut lines = Vec::new();
    fn add(
        lines: &mut Vec<erpx_finance_server::public::JournalLineInput>,
        account: &str,
        debit: i64,
        credit: i64,
        description: &str,
    ) {
        if debit != 0 || credit != 0 {
            lines.push(erpx_finance_server::public::JournalLineInput {
                account_id: account.to_owned(),
                description: Some(description.to_owned()),
                debit: decimal_minor(debit),
                credit: decimal_minor(credit),
                dimensions: None,
            });
        }
    }
    add(
        &mut lines,
        &profile.wip_account_id,
        total,
        0,
        "Production work in progress",
    );
    add(
        &mut lines,
        &profile.labor_account_id,
        0,
        labor,
        "Actual labor clearing",
    );
    add(
        &mut lines,
        &profile.overhead_account_id,
        0,
        overhead,
        "Actual overhead clearing",
    );
    lines
}

const REPORT_PERIOD_SQL: &str = "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' AND start_date<=$2 AND end_date>=$2 ORDER BY start_date DESC,id LIMIT 1";

async fn read_report_period(
    c: &mut PgConnection,
    company: &str,
    entry_date: &str,
) -> Result<String, Error> {
    let period: Option<String> = sqlx::query_scalar(REPORT_PERIOD_SQL)
    .bind(company)
    .bind(entry_date)
    .fetch_optional(&mut *c)
    .await?;
    match period {
        Some(period) => Ok(period),
        None => Err(invalid(
            "MANUFACTURING_PERIOD_REQUIRED",
            "Open a Finance period covering the production entry date.",
        )
        .into()),
    }
}

fn report_workflow_request(request: &ReportPostingRequest) -> Result<WorkflowRequest, Error> {
    Ok(WorkflowRequest {
        key: request.key.clone(),
        operation: "manufacturing.order.report".to_owned(),
        record_id: request.order_id.clone(),
        input: CommandJson::from_serializable(&json!({
            "orderId": request.order_id,
            "orderVersion": request.order_version,
        }))?,
    })
}

pub struct ManufacturingReportPostingPort {
    holding_id: HoldingId,
    clock: ReportPostingClock,
}

impl ManufacturingReportPostingPort {
    pub fn new(holding_id: HoldingId, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self {
            holding_id,
            clock: ReportPostingClock(clock),
        }
    }

    fn finance_actor(
        &self,
        actor: &ProductionOrderActor,
        assignment_id: &str,
    ) -> Result<FinanceActor, Error> {
        let binding = || {
            conflict(
                "MANUFACTURING_FINANCE_BINDING_REQUIRED",
                "The production Finance posting is unavailable.",
            )
        };
        Ok(FinanceActor {
            holding_id: self.holding_id.clone(),
            company_id: actor.company_id.clone(),
            user_id: UserId::new(actor.user_id.clone()).map_err(|_| binding())?,
            assignment_id: AssignmentId::new(assignment_id.to_owned())
                .map_err(|_| binding())?,
        })
    }
}

impl ProductionOrderReportPostingPort for ManufacturingReportPostingPort {
    fn prepare_report<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ProductionOrderActor,
        assignment_id: &'a str,
        request: &'a ReportPostingRequest,
    ) -> ProductionOrderPostingFuture<'a, Option<ReportPostingPrepared>> {
        Box::pin(async move {
            let total = request.total().ok_or_else(|| {
                invalid(
                    "MONEY_OVERFLOW",
                    "Production costs exceed ledger precision.",
                )
            })?;
            if request.labor_minor < 0 || request.overhead_minor < 0 {
                return Err(invalid(
                    "MONEY_OVERFLOW",
                    "Production costs exceed ledger precision.",
                )
                .into());
            }
            if total == 0 {
                return Ok(None);
            }
            let profile = read_approved_profile(connection, actor.company_id.as_str()).await?;
            let period =
                read_report_period(connection, actor.company_id.as_str(), &request.entry_date)
                    .await?;
            let finance_actor = self.finance_actor(actor, assignment_id)?;
            let workflow_request = report_workflow_request(request)?;
            let lines = report_journal_lines(
                &profile,
                request.labor_minor,
                request.overhead_minor,
                total,
            );
            let prepared = prepare_order_journal(
                connection,
                &finance_actor,
                &self.clock,
                &workflow_request,
                &request.entry_date,
                &period,
                &profile,
                "report",
                request.order_version,
                lines,
            )
            .await?;
            Ok(Some(ReportPostingPrepared {
                journal_id: prepared.journal_id().to_owned(),
                request: request.clone(),
            }))
        })
    }

    fn persist_report<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a ProductionOrderActor,
        assignment_id: &'a str,
        prepared: &'a ReportPostingPrepared,
    ) -> ProductionOrderPostingFuture<'a, ()> {
        Box::pin(async move {
            let request = &prepared.request;
            let total = request.total().ok_or_else(|| {
                invalid(
                    "MONEY_OVERFLOW",
                    "Production costs exceed ledger precision.",
                )
            })?;
            if total <= 0 || request.labor_minor < 0 || request.overhead_minor < 0 {
                return Err(invalid(
                    "MONEY_OVERFLOW",
                    "Production costs exceed ledger precision.",
                )
                .into());
            }
            lock_money_snapshot_sources(connection).await?;
            let profile = read_approved_profile(connection, actor.company_id.as_str()).await?;
            let period =
                read_report_period(connection, actor.company_id.as_str(), &request.entry_date)
                    .await?;
            let finance_actor = self.finance_actor(actor, assignment_id)?;
            let workflow_request = report_workflow_request(request)?;
            let lines = report_journal_lines(
                &profile,
                request.labor_minor,
                request.overhead_minor,
                total,
            );
            let journal = prepare_order_journal(
                connection,
                &finance_actor,
                &self.clock,
                &workflow_request,
                &request.entry_date,
                &period,
                &profile,
                "report",
                request.order_version,
                lines,
            )
            .await?;
            if journal.journal_id() != prepared.journal_id.as_str() {
                return Err(conflict(
                    "MANUFACTURING_FINANCE_BINDING_REQUIRED",
                    "The production Finance posting is unavailable.",
                )
                .into());
            }
            PgJournalStore::new(self.holding_id.clone(), actor.company_id.clone(), connection)
                .persist(&journal)
                .await
                .map_err(journal_error)?;
            let now = self.clock.now().get();
            sqlx::query(
                "INSERT INTO manufacturing_order_postings(id,company_id,order_id,source_order_version,phase,profile_id,profile_version,journal_id,currency,amount_minor,account_snapshot_json,created_by,created_at) VALUES($1,$2,$3,$4,'report',$5,$6,$7,$8,$9,$10,$11,$12)",
            )
            .bind(format!("mfg-posting-{}", request.key))
            .bind(actor.company_id.as_str())
            .bind(&request.order_id)
            .bind(request.order_version)
            .bind(&profile.id)
            .bind(profile.version)
            .bind(prepared.journal_id.as_str())
            .bind(&profile.currency)
            .bind(total)
            .bind(&profile.account_snapshot)
            .bind(&actor.user_id)
            .bind(now)
            .execute(&mut *connection)
            .await
            .map_err(|error| {
                tracing::error!(
                    order_id = request.order_id.as_str(),
                    phase = "report",
                    sqlstate = ?error.as_database_error().and_then(|db| db.code()),
                    error = %error,
                    "production posting insert failed"
                );
                conflict(
                    "MANUFACTURING_FINANCE_BINDING_REQUIRED",
                    "The production posting could not be recorded.",
                )
            })?;
            for (n, (kind, amount)) in [
                ("labor", request.labor_minor),
                ("overhead", request.overhead_minor),
            ]
            .into_iter()
            .filter(|(_, amount)| *amount > 0)
            .enumerate()
            {
                let movement_id = format!("mfg-movement-{}-{n}", request.key);
                sqlx::query(
                    "INSERT INTO manufacturing_cost_movements(id,company_id,order_id,movement_kind,quantity_milli,amount_minor,journal_id,source_type,source_id,occurred_on,version,created_by,created_at) VALUES($1,$2,$3,$4,0,$5,$6,'production_event',$7,$8,1,$9,$10)",
                )
                .bind(&movement_id)
                .bind(actor.company_id.as_str())
                .bind(&request.order_id)
                .bind(kind)
                .bind(amount)
                .bind(prepared.journal_id.as_str())
                .bind(format!("mfg-event-{}", request.key))
                .bind(&request.entry_date)
                .bind(&actor.user_id)
                .bind(now)
                .execute(&mut *connection)
                .await?;
                let snapshot = prepare_money_snapshot(
                    connection,
                    &actor.company_id,
                    MoneySnapshotInput {
                        source_type: "manufacturing_cost_movement".to_owned(),
                        source_id: movement_id,
                        amount_kind: kind.to_owned(),
                        transaction_date: request.entry_date.clone(),
                        currency: profile.currency.clone(),
                        currency_scale: Some(2),
                        amount_units: amount,
                    },
                    &self.clock,
                )
                .await?;
                snapshot.persist(&mut *connection).await?;
            }
            Ok(())
        })
    }
}

struct Ids;

impl IdentifierSource for Ids {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}

fn context_value(current: &AuthorizedWorkContext) -> Value {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    json!({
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
            erpx_identity_access_server::public::work_context::WorkScopeKind::Holding => "holding",
            erpx_identity_access_server::public::work_context::WorkScopeKind::Branch => "branch",
            erpx_identity_access_server::public::work_context::WorkScopeKind::Department => "department",
        },
        "modules": current.modules(),
        "permissions": current.command_iam_metadata().permissions,
        "expiresAt": current.expires_at(),
    })
}

impl<C: Clock + Send + Sync + 'static> ManufacturingOrderCommand<C> {
    #[allow(clippy::too_many_arguments)]
    pub async fn change<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        id: String,
        action: ManufacturingOrderAction,
        input: ManufacturingOrderInput,
        wire: CommandJson,
        key: CommandKey,
    ) -> Result<ManufacturingOrderOutcome, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        input.validate(action)?;
        if id.is_empty() || id.len() > 200 {
            return Err(invalid(
                "MANUFACTURING_ORDER_INVALID",
                "Use a current production order.",
            )
            .into());
        }
        let expected_company = self.company.clone();
        let company = self.company.clone();
        let clock = self.clock.clone();
        let operation = format!("manufacturing.order.{}", action.as_str());
        let request = WorkflowRequest {
            key: key.as_str().to_owned(),
            operation: operation.clone(),
            record_id: id.clone(),
            input: wire,
        };
        let purpose = CapabilityPurpose::SettleExisting;
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                workspace()?,
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::AnyOf(vec![action.permission().into()]),
                    module: Some("manufacturing".into()),
                    destination: operation,
                    api: true,
                },
                OrderSources,
                move |c, current| {
                    let expected_company = expected_company.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let request = request.clone();
                    let input = input.clone();
                    let id = id.clone();
                    Box::pin(async move {
                        if current.selection().workspace().company_id != expected_company {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "MANUFACTURING_SCOPE_REQUIRED",
                                "Choose the current authorized Company workspace.",
                            )
                            .into());
                        }
                        current.require_permission(action.permission())?;
                        let mode = manufacturing_purchase_mode()?;
                        let mut authority = Authority {
                            current,
                            request: &request,
                            clock: clock.as_ref(),
                            catalogue: current_package_catalogue()?,
                            purchase: None,
                            mode,
                            capabilities: action.capabilities(),
                            purpose,
                            permission: action.permission(),
                        };
                        let mut effects = OrderEffects {
                            current,
                            company: &company,
                            clock: clock.as_ref(),
                            request: &request,
                            id: &id,
                            action,
                            input: &input,
                            order: None,
                            lines: Vec::new(),
                            issue_plan: Vec::new(),
                            returns: Vec::new(),
                            lot_returns: Vec::new(),
                            profile: None,
                            entry_date: String::new(),
                            journal: None,
                            money: Vec::new(),
                            evidence: None,
                        };
                        let mut ids = Ids;
                        let outcome: CommandOutcome = PgCommandLedger::new(
                            company.clone(),
                            c,
                            &mut authority,
                            clock.as_ref(),
                            &mut ids,
                        )
                        .execute(&request, &mut effects)
                        .await?;
                        Ok(ManufacturingOrderOutcome {
                            result: outcome.result,
                            context: context_value(current),
                        })
                    })
                },
            )
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ManufacturingOrderAction, ManufacturingOrderInput, REPORT_PERIOD_SQL, WireOutputAllocation,
        issue_stock_version, utc_date, valid_date,
    };

    #[test]
    fn cancel_action_uses_the_native_owner_contract() {
        let action = ManufacturingOrderAction::parse("cancel").expect("cancel is native");
        assert_eq!(action.as_str(), "cancel");
        assert_eq!(action.status(), "cancelled");
        assert_eq!(action.permission(), "records.write");
        assert!(action.capabilities().contains(&"manufacturing.execution"));
        assert!(action.capabilities().contains(&"inventory.stock-core"));
        assert!(!action.capabilities().contains(&"manufacturing.costs"));
        assert!(!action.capabilities().contains(&"finance.production-costing"));
        let scrap = ManufacturingOrderAction::parse("scrap").expect("scrap is native");
        assert_eq!(scrap.as_str(), "scrap");
        assert_eq!(scrap.status(), "cancelled");
        assert_eq!(scrap.permission(), "records.review");
        assert!(scrap.capabilities().contains(&"finance.production-costing"));
    }

    #[test]
    fn utc_date_derives_the_retained_iso_day() {
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(1_700_000_000_000), "2023-11-14");
    }

    #[test]
    fn cancel_return_plan_reverses_issue_moves() {
        use super::{plan_cancel_return, ReturnLinePlan};
        let moves = vec![
            ("mat-1".to_owned(), -2_000_i64, -1_000_i64),
            ("mat-2".to_owned(), -500_i64, -250_i64),
        ];
        assert_eq!(
            plan_cancel_return(&moves, 1_250).expect("return plan"),
            vec![
                ReturnLinePlan {
                    product_id: "mat-1".to_owned(),
                    quantity_milli: 2_000,
                    value_minor: 1_000,
                },
                ReturnLinePlan {
                    product_id: "mat-2".to_owned(),
                    quantity_milli: 500,
                    value_minor: 250,
                },
            ]
        );
        assert!(plan_cancel_return(&moves, 1_000).is_err());
        assert!(plan_cancel_return(&moves, 0).is_err());
        assert!(plan_cancel_return(&[], 0).expect("empty return").is_empty());
        assert!(plan_cancel_return(&[], 1).is_err());
        assert!(plan_cancel_return(&[("mat-1".to_owned(), 2_000, -1_000)], 1_000).is_err());
        assert!(plan_cancel_return(&[("".to_owned(), -2_000, -1_000)], 1_000).is_err());
        assert!(plan_cancel_return(&[("mat-1".to_owned(), -2_000, 1_000)], 0).is_err());
    }

    #[test]
    fn cancel_journal_returns_materials_from_wip() {
        use super::{journal_lines, ApprovedProfile, ManufacturingOrderAction};
        let profile = ApprovedProfile {
            id: "profile-1".to_owned(),
            chart_id: "chart-1".to_owned(),
            inventory_account_id: "acct-inv".to_owned(),
            wip_account_id: "acct-wip".to_owned(),
            labor_account_id: "acct-lab".to_owned(),
            overhead_account_id: "acct-ovh".to_owned(),
            scrap_account_id: "acct-scr".to_owned(),
            version: 2,
            currency: "THB".to_owned(),
            account_snapshot: "{}".to_owned(),
        };
        let lines = journal_lines(&profile, ManufacturingOrderAction::Cancel, 700, 700);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].account_id, "acct-inv");
        assert_eq!(lines[0].debit, "7.00");
        assert_eq!(lines[0].credit, "0.00");
        assert_eq!(lines[1].account_id, "acct-wip");
        assert_eq!(lines[1].debit, "0.00");
        assert_eq!(lines[1].credit, "7.00");
        assert!(journal_lines(&profile, ManufacturingOrderAction::Cancel, 0, 0).is_empty());
    }

    #[test]
    fn cancel_reversal_requires_finance_capabilities_only_for_released_reversal() {
        use super::{CANCEL_REVERSAL_CAPABILITIES, cancel_reversal_capabilities};
        assert_eq!(cancel_reversal_capabilities("planned", 1), None);
        assert_eq!(cancel_reversal_capabilities("reserved", 1), None);
        assert_eq!(cancel_reversal_capabilities("planned", 0), None);
        assert_eq!(cancel_reversal_capabilities("reserved", 0), None);
        assert_eq!(cancel_reversal_capabilities("in_progress", 0), None);
        assert_eq!(cancel_reversal_capabilities("in_progress", -1), None);
        assert_eq!(
            cancel_reversal_capabilities("in_progress", 1),
            Some(CANCEL_REVERSAL_CAPABILITIES)
        );
        assert_eq!(CANCEL_REVERSAL_CAPABILITIES.len(), 2);
        assert!(CANCEL_REVERSAL_CAPABILITIES.contains(&"manufacturing.costs"));
        assert!(CANCEL_REVERSAL_CAPABILITIES.contains(&"finance.production-costing"));
    }

    #[test]
    fn issue_stock_version_allows_only_the_consume_trigger_bump() {
        assert_eq!(issue_stock_version(2, 2), Some(2));
        assert_eq!(issue_stock_version(2, 3), Some(3));
        assert_eq!(issue_stock_version(2, 4), None);
        assert_eq!(issue_stock_version(2, 1), None);
        assert_eq!(issue_stock_version(i64::MAX, i64::MAX), Some(i64::MAX));
        assert_eq!(issue_stock_version(i64::MAX, i64::MIN), None);
    }

    struct FixedClock(erpx_platform_shared_server::public::TimestampMillis);

    impl erpx_platform_shared_server::public::Clock for FixedClock {
        fn now(&self) -> erpx_platform_shared_server::public::TimestampMillis {
            self.0
        }
    }

    #[tokio::test]
    async fn pg_issue_posting_persists_journal_posting_movement_and_snapshot() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            eprintln!("skipping issue posting Postgres: ERPX_TEST_ADMIN_URL absent");
            return;
        }
        super::fixture::with_database(2, |pool| async move {
            use erpx_platform_runtime_server::public::postgres::{
                MigrationTrack, load_migrations, migrate_database,
            };
            use sqlx::Connection;
            let root =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
            let files = load_migrations(root, MigrationTrack::HoldingWrite)
                .await
                .unwrap();
            migrate_database(&pool, MigrationTrack::HoldingWrite, &files)
                .await
                .unwrap();
            sqlx::raw_sql(
                "INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,created_by,created_at,updated_at) VALUES('chart-1','company-1','Main','THB','accrual','user-1',0,0); \
                 INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,created_at,updated_at) VALUES('acct-inv','company-1','chart-1','1001','Inventory','asset','THB',0,0),('acct-wip','company-1','chart-1','1002','WIP','asset','THB',0,0),('acct-lab','company-1','chart-1','6001','Labor','expense','THB',0,0),('acct-ovh','company-1','chart-1','6002','Overhead','expense','THB',0,0),('acct-scr','company-1','chart-1','6003','Scrap','expense','THB',0,0); \
                 INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES('period-1','company-1','December','2026-12-01','2026-12-31',0); \
                 INSERT INTO manufacturing_accounting_profiles(id,company_id,chart_id,currency,inventory_account_id,wip_account_id,labor_account_id,overhead_account_id,scrap_account_id,status,version,created_by,reviewed_by,created_at,updated_at) VALUES('profile-1','company-1','chart-1','THB','acct-inv','acct-wip','acct-lab','acct-ovh','acct-scr','approved',2,'creator-1','reviewer-1',1,1); \
                 INSERT INTO commerce_products(id,company_id,sku,name,price_minor) VALUES('out-1','company-1','OUT-1','Output',0),('mat-1','company-1','MAT-1','Material',0); \
                 INSERT INTO organization_nodes(id,kind,slug,display_name,company_id) VALUES('company-1','company','co','Company','company-1'),('branch-1','branch','main','Main','company-1'); \
                 INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('wh-1','company-1','branch-1','WH1','Main'); \
                 INSERT INTO manufacturing_specifications(id,company_id,name,mode,output_product_id,batch_quantity_milli,expected_yield_bps,created_by,created_at,updated_at) VALUES('spec-1','company-1','Spec','bom','out-1',4000,10000,'user-1',1,1); \
                 INSERT INTO manufacturing_specification_lines(id,specification_id,product_id,quantity_milli,ordinal) VALUES('line-1','spec-1','mat-1',1001,1); \
                 INSERT INTO planning_scenarios(id,company_id,branch_id,warehouse_id,specification_id,specification_version,demand_quantity_milli,due_date,capacity_minutes,shortages_json,created_by,created_at,updated_at) VALUES('scen-1','company-1','branch-1','wh-1','spec-1',1,10000,'2026-12-31',0,'[]','user-1',1,1); \
                 INSERT INTO planning_recommendations(id,scenario_id,scenario_version,recommended_quantity_milli,required_minutes,feasible_date,created_by,created_at,updated_at) VALUES('rec-1','scen-1',1,10000,0,'2026-12-31','user-1',1,1); \
                 INSERT INTO manufacturing_orders(id,company_id,branch_id,warehouse_id,recommendation_id,specification_id,specification_version,planned_quantity_milli,status,created_by,version,created_at,updated_at) VALUES('order-1','company-1','branch-1','wh-1','rec-1','spec-1',1,10000,'reserved','user-1',3,1,1); \
                 INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES('wh-1','mat-1',10000,5000,3); \
                 INSERT INTO manufacturing_material_reservations(id,order_id,warehouse_id,product_id,quantity_milli,consumed_milli,released_milli,expires_at,created_by,created_at) VALUES('res-1','order-1','wh-1','mat-1',2000,0,0,1797788268810,'user-1',1); \
                 INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at) VALUES('fx-1','company-1','THB','2026-12-20',36,'user-1',1)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let mut conn = pool.raw().acquire().await.unwrap();
            let mut tx = conn
                .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
                .await
                .unwrap();
            let profile = super::read_approved_profile(&mut tx, "company-1")
                .await
                .unwrap();
            super::functional_currency_guard(
                &mut tx,
                "company-1",
                &profile.chart_id,
                &profile.inventory_account_id,
            )
            .await
            .unwrap();
            let period = super::read_period(&mut tx, "company-1", "2026-12-20")
                .await
                .unwrap();
            let now = 1797784800000_i64;
            let clock = FixedClock(
                erpx_platform_shared_server::public::TimestampMillis::new(now),
            );
            let company =
                erpx_platform_shared_server::public::CompanyId::new("company-1").unwrap();
            let actor = erpx_finance_server::public::FinanceActor {
                user_id: erpx_platform_shared_server::public::UserId::new("user-1").unwrap(),
                holding_id: erpx_platform_shared_server::public::HoldingId::new("holding-1")
                    .unwrap(),
                company_id: company.clone(),
                assignment_id: erpx_platform_shared_server::public::AssignmentId::new(
                    "assignment-1",
                )
                .unwrap(),
            };
            let request = erpx_workflow_server::public::commands::WorkflowRequest {
                key: "fleet763-issue-key".to_owned(),
                operation: "manufacturing.order.issue".to_owned(),
                record_id: "order-1".to_owned(),
                input: erpx_workflow_server::public::commands::CommandJson::from_serializable(
                    &serde_json::json!({}),
                )
                .unwrap(),
            };
            let lines = super::journal_lines(
                &profile,
                ManufacturingOrderAction::Issue,
                1000,
                1000,
            );
            let journal = super::prepare_order_journal(
                &mut tx,
                &actor,
                &clock,
                &request,
                "2026-12-20",
                &period,
                &profile,
                "issue",
                4,
                lines,
            )
            .await
            .unwrap();
            erpx_finance_server::public::money_snapshot::lock_money_snapshot_sources(&mut tx)
                .await
                .unwrap();
            let snapshot =
                erpx_finance_server::public::money_snapshot::prepare_money_snapshot(
                    &mut tx,
                    &company,
                    erpx_finance_server::public::money_snapshot::MoneySnapshotInput {
                        source_type: "manufacturing_cost_movement".to_owned(),
                        source_id: "mfg-movement-fleet763-issue-key-0".to_owned(),
                        amount_kind: "material_issue".to_owned(),
                        transaction_date: "2026-12-20".to_owned(),
                        currency: "THB".to_owned(),
                        currency_scale: Some(2),
                        amount_units: 1000,
                    },
                    &clock,
                )
                .await
                .unwrap();
            super::persist_journal_and_posting(
                &mut tx,
                &actor.holding_id,
                &company,
                Some(journal),
                Some(&profile),
                "issue",
                1000,
                0,
                4,
                "fleet763-issue-key",
                "order-1",
                "2026-12-20",
                "user-1",
                now,
            )
            .await
            .unwrap();
            snapshot.persist(&mut tx).await.unwrap();
            tx.commit().await.unwrap();
            let counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*) FROM finance_journals WHERE company_id='company-1' AND source_type='manufacturing_issue'),(SELECT count(*) FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id='company-1' AND j.source_type='manufacturing_issue'),(SELECT count(*) FROM manufacturing_order_postings WHERE order_id='order-1'),(SELECT count(*) FROM manufacturing_cost_movements WHERE order_id='order-1'),(SELECT count(*) FROM money_transaction_snapshots WHERE company_id='company-1' AND source_type='manufacturing_cost_movement')",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(counts, (1, 2, 1, 1, 1));
        })
        .await;
    }

    #[test]
    fn entry_date_validation_rejects_malformed_dates() {
        assert!(valid_date("2026-11-13"));
        assert!(!valid_date("2026-13-13"));
        assert!(!valid_date("2026-11-3"));
        assert!(!valid_date("13/11/2026"));
        assert!(!valid_date("2026/11/13"));
        assert!(!valid_date("2026a11b13"));
        assert!(!valid_date("2026-02-29"));
        assert!(valid_date("2028-02-29"));
        assert!(!valid_date("2026-02-30"));
        assert!(!valid_date("2026-04-31"));
        assert!(!valid_date("2026-00-10"));
        assert!(!valid_date("2026-01-00"));
    }

    #[test]
    fn pass_qc_output_allocations_follow_the_retained_schema() {
        let input = |allocation: WireOutputAllocation| ManufacturingOrderInput {
            expected_version: 1,
            reason: Some("accept the reported output".into()),
            entry_date: None,
            material_lot_allocations: Vec::new(),
            output_lot_allocations: vec![allocation],
            attachment_set_ids: Vec::new(),
        };
        let allocation = |lot_code: Option<&str>,
                          serial_number: Option<&str>,
                          expiry_date: Option<&str>| {
            WireOutputAllocation {
                quantity: "1".into(),
                lot_code: lot_code.map(str::to_owned),
                serial_number: serial_number.map(str::to_owned),
                expiry_date: expiry_date.map(str::to_owned),
            }
        };
        let lot121 = "L".repeat(121);
        let serial121 = "S".repeat(121);
        for invalid in [
            allocation(Some("  "), None, None),
            allocation(Some(lot121.as_str()), None, None),
            allocation(None, Some(serial121.as_str()), None),
            allocation(None, None, Some("2027-02-30")),
            allocation(None, None, Some("2027/03/01")),
        ] {
            let error = input(invalid)
                .validate(ManufacturingOrderAction::PassQc)
                .unwrap_err();
            assert_eq!(error.code, "MANUFACTURING_LOT_INVALID");
        }
        let lot120 = "L".repeat(120);
        input(allocation(Some(lot120.as_str()), None, None))
            .validate(ManufacturingOrderAction::PassQc)
            .unwrap();
        let trimmed = input(allocation(
            Some("  LOT-1  "),
            Some("  S1 "),
            Some("2027-03-01"),
        ));
        trimmed
            .validate(ManufacturingOrderAction::PassQc)
            .unwrap();
        let parsed = trimmed.output_allocations().unwrap();
        assert_eq!(parsed[0].lot_code.as_deref(), Some("LOT-1"));
        assert_eq!(parsed[0].serial_number.as_deref(), Some("S1"));
        assert_eq!(parsed[0].expiry_date.as_deref(), Some("2027-03-01"));
    }

    #[test]
    fn report_period_sql_has_two_params() {
        assert!(REPORT_PERIOD_SQL.contains("$1"));
        assert!(REPORT_PERIOD_SQL.contains("$2"));
        assert!(!REPORT_PERIOD_SQL.contains("$3"));
        assert_eq!(REPORT_PERIOD_SQL.matches('$').count(), 3);
    }
}
