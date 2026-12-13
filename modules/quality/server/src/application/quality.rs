//! Native Quality read and cancellation use cases.
//!
//! The repository owns the current Holding transaction and SQL effects; this
//! layer owns current permission, Company/branch/department scope, the
//! retained decision order and the Qualified error codes. It never mints IAM,
//! purchase or Workflow authority.
use crate::domain::quality::{
    CancellationAction, HoldStatus, InspectionResult, QualityDecision,
    QualityHoldFacts, QualityMetric, next_action,
    quality_decision_with_same_person,
    validate_reason,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, RecordId, UserId,
};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

pub type QualityFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct QualityActor {
    pub user_id: UserId,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub permissions: Vec<String>,
}

impl QualityActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn can(&self, permission: &str) -> bool {
        self.has(permission)
    }
}

fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "QUALITY_SCOPE_REQUIRED",
        "Use a Company or Branch quality assignment.",
    )
}

fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "QUALITY_ACCESS_CHANGED",
        "Choose a current authorized Quality assignment.",
    )
}

fn hold_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "QUALITY_HOLD_NOT_FOUND",
        "Quality hold not found.",
    )
}

fn require_read(actor: &QualityActor) -> Result<(), BusinessError> {
    if actor.department_id.is_some() {
        return Err(scope_required());
    }
    if !actor.has("quality.read") {
        return Err(access_changed());
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityHold {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub lot_id: Option<String>,
    pub reason: String,
    pub due_date: String,
    pub status: HoldStatus,
    pub created_by: String,
    pub last_inspector: Option<String>,
    pub last_result: Option<InspectionResult>,
    pub released_by: Option<String>,
    pub release_reason: Option<String>,
    pub released_at: Option<i64>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub spec_id: Option<String>,
    pub spec_version: Option<i64>,
    pub quantity_scope: String,
    pub held_quantity_milli: Option<i64>,
    pub source_type: Option<String>,
    pub source_id: Option<String>,
    pub cancel_requested_by: Option<String>,
    pub cancel_reason: Option<String>,
    pub cancelled_by: Option<String>,
    pub cancelled_at: Option<i64>,
    pub disposition_kind: Option<String>,
    pub disposition_reason: Option<String>,
    pub disposition_requested_by: Option<String>,
    pub disposition_count_id: Option<String>,
    pub disposition_quantity_milli: Option<i64>,
    pub disposed_by: Option<String>,
    pub disposed_at: Option<i64>,
    pub inspection_count: i64,
}

impl QualityHold {
    pub fn facts(&self) -> QualityHoldFacts {
        QualityHoldFacts {
            id: self.id.clone(),
            status: self.status,
            version: self.version,
            created_by: self.created_by.clone(),
            cancel_requested_by: self.cancel_requested_by.clone(),
            last_inspector: self.last_inspector.clone(),
            last_result: self.last_result,
            has_inspections: self.inspection_count > 0,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityInspection {
    pub id: String,
    pub hold_id: String,
    pub reviewed_version: i64,
    pub result: InspectionResult,
    pub evidence: String,
    pub inspected_by: String,
    pub created_at: i64,
    pub spec_id: Option<String>,
    pub spec_version: Option<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityMeasurement {
    pub id: String,
    pub inspection_id: String,
    pub metric_id: String,
    pub code: String,
    pub label: String,
    pub unit: String,
    pub minimum: Option<String>,
    pub maximum: Option<String>,
    pub measured_value: String,
    pub passed: bool,
    pub ordinal: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityCancellation {
    pub id: String,
    pub hold_id: String,
    pub version: i64,
    pub action: CancellationAction,
    pub reason: String,
    pub actor_id: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityDisposition {
    pub id: String,
    pub hold_id: String,
    pub count_id: String,
    pub action: String,
    pub actor_id: String,
    pub reviewed_version: i64,
    pub reason: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityAlert {
    pub id: String,
    pub hold_id: String,
    pub phase: String,
    pub source_version: i64,
    pub due_date: String,
    pub detected_at: i64,
    pub version: i64,
    pub acknowledged_by: Option<String>,
    pub acknowledged_at: Option<i64>,
    pub reason: Option<String>,
}

/// Product and warehouse labels for one hold. These are bounded source facts
/// for the product response; they never grant Quality authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityHoldProduct {
    pub product_name: String,
    pub product_unit: String,
    pub tracking_mode: String,
    pub warehouse_name: String,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub expiry_date: Option<String>,
    /// Number of currently eligible independent Quality recipients. Zero is a
    /// retained blocker fact, not proof that no recipient could be assigned.
    pub eligible_count: i64,
}

impl QualityHoldProduct {
    pub fn empty() -> Self {
        Self {
            product_name: String::new(),
            product_unit: String::new(),
            tracking_mode: String::new(),
            warehouse_name: String::new(),
            lot_code: None,
            serial_number: None,
            expiry_date: None,
            eligible_count: 0,
        }
    }
}

/// One selectable stock location on the Quality workspace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityStock {
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub version: i64,
    pub product_name: String,
    pub tracking_mode: String,
    pub warehouse_name: String,
}

/// One lot/serial balance on the Quality workspace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityLot {
    pub id: String,
    pub warehouse_id: String,
    pub product_id: String,
    pub quantity_milli: i64,
    pub balance_version: i64,
    pub product_name: String,
    pub warehouse_name: String,
    pub tracking_mode: String,
    pub lot_code: Option<String>,
    pub serial_number: Option<String>,
    pub expiry_date: Option<String>,
    pub quality_held: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityProduct {
    pub id: String,
    pub sku: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualitySpecification {
    pub id: String,
    pub product_id: String,
    pub name: String,
    pub status: crate::domain::quality::SpecStatus,
    pub version: i64,
    pub sku: String,
    pub product_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityWorkspaceData {
    pub holds: Vec<QualityHold>,
    pub hold_products: BTreeMap<String, QualityHoldProduct>,
    pub stock: Vec<QualityStock>,
    pub lots: Vec<QualityLot>,
    pub products: Vec<QualityProduct>,
    pub specifications: Vec<QualitySpecification>,
    pub specification_metrics: Vec<QualityMetric>,
    pub alerts: Vec<QualityAlert>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityDetailData {
    pub hold: QualityHold,
    pub product: QualityHoldProduct,
    pub inspections: Vec<QualityInspection>,
    pub measurements: Vec<QualityMeasurement>,
    pub cancellations: Vec<QualityCancellation>,
    pub dispositions: Vec<QualityDisposition>,
    pub spec_metrics: Vec<QualityMetric>,
    pub alerts: Vec<QualityAlert>,
}

/// Detail source facts excluding cancellation history, which is fetched via
/// an explicit complete-history page contract rather than an empty array.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityDetailCoreData {
    pub hold: QualityHold,
    pub product: QualityHoldProduct,
    pub inspections: Vec<QualityInspection>,
    pub measurements: Vec<QualityMeasurement>,
    pub dispositions: Vec<QualityDisposition>,
    pub spec_metrics: Vec<QualityMetric>,
    pub alerts: Vec<QualityAlert>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityHoldView {
    pub hold: QualityHold,
    pub product: QualityHoldProduct,
    pub decision: QualityDecision,
    pub next_action: &'static str,
}

/// Native Quality workspace product response.
///
/// Contract (`GET /api/v1/holdings/{slug}/quality` in `quality_http`):
/// `holds[]` carries the hold row plus `productName`, `productUnit`,
/// `trackingMode`, `warehouseName`, `lotCode`, `serialNumber`, `expiryDate`,
/// `eligibleCount`, `decision` and `nextAction`; `stock[]` carries
/// `warehouseId`, `productId`, `quantityMilli`, `version`, `productName`,
/// `trackingMode`, `warehouseName`; `lots[]` adds `balanceVersion`,
/// `lotCode`, `serialNumber`, `expiryDate`, `qualityHeld`; `products[]` carries
/// `id`, `sku`, `name`; `specifications[]` carries the specification row plus
/// `sku`/`productName`; `specMetrics[]` is the retained Company metric set;
/// and `canHold`/`canManageSpecs` are the current actor's decisions. All
/// arrays are bounded by the same limits as the owner reads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityWorkspace {
    pub holds: Vec<QualityHoldView>,
    pub stock: Vec<QualityStock>,
    pub lots: Vec<QualityLot>,
    pub products: Vec<QualityProduct>,
    pub specifications: Vec<QualitySpecification>,
    pub specification_metrics: Vec<QualityMetric>,
    pub can_hold: bool,
    pub can_manage_specs: bool,
}

/// Native Quality detail product response.
///
/// Contract (`GET /api/v1/holdings/{slug}/quality/{id}`): `hold` is the same
/// enriched hold object as the workspace; `inspections`, `measurements`,
/// `cancellations`, `dispositions`, `specMetrics` and `alerts` retain the
/// existing bounded shapes. `hold.decision`/`hold.nextAction` are the current
/// actor's decisions and `hold.version` is the exact row version the page must
/// send back on the next command.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityDetail {
    pub hold: QualityHoldView,
    pub inspections: Vec<QualityInspection>,
    pub measurements: Vec<QualityMeasurement>,
    pub cancellations: Vec<QualityCancellation>,
    pub dispositions: Vec<QualityDisposition>,
    pub spec_metrics: Vec<QualityMetric>,
    pub alerts: Vec<QualityAlert>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityDetailCore {
    pub hold: QualityHoldView,
    pub inspections: Vec<QualityInspection>,
    pub measurements: Vec<QualityMeasurement>,
    pub dispositions: Vec<QualityDisposition>,
    pub spec_metrics: Vec<QualityMetric>,
    pub alerts: Vec<QualityAlert>,
}

pub fn quality_detail_core_from_source(
    actor: &QualityActor,
    data: QualityDetailCoreData,
) -> Result<QualityDetailCore, BusinessError> {
    quality_detail_core_with_same_person(actor, data, &|user| actor.user_id.as_str() == user)
}

/// The predicate is sourced from the selected actor's current Identity facts.
pub fn quality_detail_core_with_same_person(
    actor: &QualityActor,
    data: QualityDetailCoreData,
    same_person: &dyn Fn(&str) -> bool,
) -> Result<QualityDetailCore, BusinessError> {
    require_read(actor)?;
    if data.hold.company_id != actor.company_id.as_str()
        || actor
            .branch_id
            .as_ref()
            .is_some_and(|branch| data.hold.branch_id != branch.as_str())
    {
        return Err(hold_not_found());
    }
    let facts = crate::domain::quality::QualityActorFacts {
        user_id: actor.user_id.as_str().to_owned(),
        can_hold: actor.can("quality.hold"),
        can_inspect: actor.can("quality.inspect"),
        can_release: actor.can("quality.release"),
        company_scope: actor.branch_id.is_none(),
    };
    let decision = quality_decision_with_same_person(&data.hold.facts(), &facts, same_person);
    let next_action = next_action(data.hold.status, data.hold.last_result, decision);
    Ok(QualityDetailCore {
        hold: QualityHoldView {
            hold: data.hold,
            product: data.product,
            decision,
            next_action,
        },
        inspections: data.inspections,
        measurements: data.measurements,
        dispositions: data.dispositions,
        spec_metrics: data.spec_metrics,
        alerts: data.alerts,
    })
}

pub trait QualityReadRepository: Send + Sync {
    fn workspace<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch: Option<&'a RecordId>,
    ) -> QualityFuture<'a, QualityWorkspaceData>;

    fn detail<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch: Option<&'a RecordId>,
        id: &'a str,
    ) -> QualityFuture<'a, Option<QualityDetailData>>;

    /// Scoped detail source facts without cancellation history. The caller
    /// keeps the unit and applies the current same-person facts in
    /// `quality_detail_core_from_source`.
    fn detail_core<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch: Option<&'a RecordId>,
        id: &'a str,
    ) -> QualityFuture<'a, Option<QualityDetailCoreData>>;
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityCancellationCommand {
    pub command_key: CommandKey,
    pub hold_id: RecordId,
    pub expected_version: i64,
    pub action: CancellationAction,
    pub reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityCancellationReceipt {
    pub id: String,
    pub hold_id: String,
    pub cancellation_id: String,
    pub status: HoldStatus,
    pub version: i64,
}

impl QualityCancellationCommand {
    /// Stable Workflow operation for the exact cancellation decision.
    pub fn operation(&self) -> String {
        format!("quality.hold.cancel.{}", self.action.as_str())
    }
}

/// Normalize before constructing a Workflow request so its fingerprint and
/// the owner effect both use the same retained command input.
pub fn normalize_quality_cancellation(
    command: &QualityCancellationCommand,
) -> Result<QualityCancellationCommand, BusinessError> {
    let reason = validate_reason(
        &command.reason,
        "QUALITY_CANCELLATION_REASON",
        "Enter a cancellation reason between 3 and 2000 characters.",
    )?;
    Ok(QualityCancellationCommand {
        reason,
        ..command.clone()
    })
}

pub trait QualityCancellationRepository: Send + Sync {
    fn cancel<'a>(
        &'a mut self,
        command: &'a QualityCancellationCommand,
        company: &'a CompanyId,
        branch: Option<&'a RecordId>,
        actor_id: &'a UserId,
        now: i64,
    ) -> QualityFuture<'a, QualityCancellationReceipt>;
}

pub fn quality_workspace<'a, R: QualityReadRepository>(
    actor: &'a QualityActor,
    repository: &'a mut R,
) -> QualityFuture<'a, QualityWorkspace> {
    quality_workspace_with_same_person(actor, repository, move |user: &str| actor.user_id.as_str() == user)
}

/// The predicate must be bound to retained Identity facts in the caller's unit.
pub fn quality_workspace_with_same_person<'a, R: QualityReadRepository, P: Fn(&str) -> bool + Send + Sync + 'a>(
    actor: &'a QualityActor,
    repository: &'a mut R,
    same_person: P,
) -> QualityFuture<'a, QualityWorkspace> {
    Box::pin(async move {
        require_read(actor)?;
        let data = repository
            .workspace(&actor.company_id, actor.branch_id.as_ref())
            .await?;
        let can_hold = actor.can("quality.hold");
        let can_manage_specs = actor.branch_id.is_none() && actor.can("quality.release");
        let actor_facts = crate::domain::quality::QualityActorFacts {
            user_id: actor.user_id.as_str().to_owned(),
            can_hold,
            can_inspect: actor.can("quality.inspect"),
            can_release: actor.can("quality.release"),
            company_scope: actor.branch_id.is_none(),
        };
        let holds = data
            .holds
            .into_iter()
            .map(|hold| {
                let decision = quality_decision_with_same_person(&hold.facts(), &actor_facts, &same_person);
                let next_action = next_action(hold.status, hold.last_result, decision);
                let product = data
                    .hold_products
                    .get(&hold.id)
                    .cloned()
                    .unwrap_or_else(QualityHoldProduct::empty);
                QualityHoldView {
                    hold,
                    product,
                    decision,
                    next_action,
                }
            })
            .collect();
        Ok(QualityWorkspace {
            holds,
            stock: data.stock,
            lots: data.lots,
            products: data.products,
            specifications: data.specifications,
            specification_metrics: data.specification_metrics,
            can_hold,
            can_manage_specs,
        })
    })
}

/// Per-hold source facts injected by the caller's unit. This mirrors the
/// retained `QualityPurchaseControls` decision: `None` means the package gate
/// is disabled, `history == false` hides the work item, and
/// `settle_existing == false` downgrades it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualitySourceAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

/// Source gate injected into the Quality work projection. Production callers
/// bind it to their held purchase/source unit; no SQL or purchase authority is
/// derived inside this owner.
pub trait SourceAccess: Send + Sync {
    fn source_access(&self, hold_id: &str) -> Result<Option<QualitySourceAccess>, BusinessError>;
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct QualityWorkSource {
    pub kind: &'static str,
    pub id: String,
    pub href: String,
    pub label: &'static str,
    pub version: i64,
}

/// Owner-side Work projection of one Quality hold. Field names and values
/// mirror the retained `qualityWork` WorkItem so the client can accept the
/// native payload without a second policy source.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityWorkItem {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub source: QualityWorkSource,
    pub action_kind: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: &'static str,
    pub updated_at: i64,
    pub queue: &'static str,
    pub can_act: bool,
    pub due_at: Option<i64>,
    pub responsible_queue: &'static str,
    pub next_action: &'static str,
    pub blocker: Option<&'static str>,
    pub relationships: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QualityWork {
    pub items: Vec<QualityWorkItem>,
}

fn due_at(value: &str) -> Option<i64> {
    const DATE: &[time::format_description::FormatItem<'static>] =
        time::macros::format_description!("[year]-[month]-[day]");
    let date = time::Date::parse(value, DATE).ok()?;
    Some(date.midnight().assume_utc().unix_timestamp() * 1000)
}

/// Pure owner projection over an already-read workspace hold set. Both the
/// Identity same-person predicate and the source gate are injected; neither
/// can be reconstructed from the projected payload.
pub fn quality_work_from_workspace(
    actor: &QualityActor,
    data: &QualityWorkspaceData,
    source_access: &dyn SourceAccess,
    same_person: &dyn Fn(&str) -> bool,
) -> Result<QualityWork, BusinessError> {
    if !actor.can("quality.read") || actor.department_id.is_some() {
        return Ok(QualityWork { items: Vec::new() });
    }
    let mut items = Vec::with_capacity(data.holds.len());
    for hold in &data.holds {
        // History gate (retained `qualityVisibleHolds`, as in the retained
        // `qualityAlertWork` filter): a resolved fact whose `history` axis
        // is false hides the hold entirely. `None` (enforcement disabled)
        // admits it, and `settle_existing == false` only downgrades below.
        let access = source_access.source_access(&hold.id)?;
        if access.as_ref().is_some_and(|access| !access.history) {
            continue;
        }
        let status = hold.status;
        let completed = status.is_terminal();
        let quality_review = matches!(
            status,
            HoldStatus::AwaitingRelease | HoldStatus::CancelPending
        );
        let creator = same_person(&hold.created_by);
        let inspector = hold.last_inspector.as_deref().is_some_and(same_person);
        let cancel_requester = hold.cancel_requested_by.as_deref().is_some_and(same_person);
        let can_disposition = status == HoldStatus::Held
            && hold.last_result == Some(InspectionResult::Fail)
            && actor.can("quality.release")
            && !creator
            && !inspector;
        let can_act = !completed
            && status != HoldStatus::DispositionPending
            && !creator
            && (if quality_review {
                actor.can("quality.release")
                    && !inspector
                    && (status != HoldStatus::CancelPending || !cancel_requester)
            } else {
                can_disposition || actor.can("quality.inspect")
            });
        let product = data
            .hold_products
            .get(&hold.id)
            .cloned()
            .unwrap_or_else(QualityHoldProduct::empty);
        let mut item = QualityWorkItem {
            id: hold.id.clone(),
            kind: "quality_hold",
            source: QualityWorkSource {
                kind: "quality_hold",
                id: hold.id.clone(),
                href: format!("/quality/{}", hold.id),
                label: "Quality hold",
                version: hold.version,
            },
            action_kind: if quality_review && can_act {
                "approval"
            } else {
                "work"
            },
            title: format!("Quality hold · {}", product.product_name),
            detail: product.warehouse_name,
            href: format!("/quality/{}", hold.id),
            status: status.as_str(),
            updated_at: hold.updated_at,
            queue: if completed {
                "completed"
            } else if can_act {
                "todo"
            } else {
                "waiting"
            },
            can_act,
            due_at: due_at(&hold.due_date),
            responsible_queue: if status == HoldStatus::DispositionPending {
                "Company Finance inventory approval"
            } else if quality_review || can_disposition {
                "Independent Quality manager"
            } else {
                "Quality inspection team"
            },
            next_action: if status == HoldStatus::DispositionPending {
                "Finance must review and post the controlled scrap adjustment"
            } else if status == HoldStatus::Disposed {
                "Scrapped with inventory and accounting evidence"
            } else if status == HoldStatus::CancelPending {
                "Review cancellation of uninspected hold"
            } else if status == HoldStatus::Cancelled {
                "Cancelled with independent evidence"
            } else if status == HoldStatus::AwaitingRelease {
                "Review passing inspection and release"
            } else if can_disposition {
                "Request controlled scrap disposal"
            } else {
                "Inspect stock and record evidence"
            },
            blocker: if !completed
                && status != HoldStatus::DispositionPending
                && eligible_count(&data.hold_products, &hold.id) == 0
            {
                Some(
                    "No eligible independent recipient; Company administrator must assign quality authority",
                )
            } else {
                None
            },
            relationships: if creator {
                vec!["requested".to_owned()]
            } else if can_act {
                vec!["approval".to_owned()]
            } else {
                vec!["team".to_owned()]
            },
        };
        if access.is_some_and(|access| !access.settle_existing) {
            item.can_act = false;
            item.action_kind = "work";
            if item.queue == "todo" {
                item.queue = "waiting";
            }
            item.relationships
                .retain(|value| value != "assigned" && value != "approval");
        }
        items.push(item);
    }
    Ok(QualityWork { items })
}

fn eligible_count(products: &BTreeMap<String, QualityHoldProduct>, id: &str) -> i64 {
    products.get(id).map_or(0, |product| product.eligible_count)
}

pub fn quality_work<'a, R: QualityReadRepository>(
    actor: &'a QualityActor,
    repository: &'a mut R,
    source_access: &'a dyn SourceAccess,
) -> QualityFuture<'a, QualityWork> {
    quality_work_with_same_person(actor, repository, source_access, move |user: &str| {
        actor.user_id.as_str() == user
    })
}

/// The same-person and source predicates must be bound to retained facts in
/// the caller's unit. This owner never derives either from a client input.
pub fn quality_work_with_same_person<
    'a,
    R: QualityReadRepository,
    P: Fn(&str) -> bool + Send + Sync + 'a,
>(
    actor: &'a QualityActor,
    repository: &'a mut R,
    source_access: &'a dyn SourceAccess,
    same_person: P,
) -> QualityFuture<'a, QualityWork> {
    Box::pin(async move {
        // Work projection deny-to-empty contract, mirroring
        // `quality_work_from_workspace` and the retained `qualityWork` gate:
        // no `quality.read`, or a department-scoped actor, contributes no
        // rows and never errors (and does not touch the repository). This is
        // deliberately not `require_read`'s fail-closed error.
        if !actor.can("quality.read") || actor.department_id.is_some() {
            return Ok(QualityWork { items: Vec::new() });
        }
        let data = repository
            .workspace(&actor.company_id, actor.branch_id.as_ref())
            .await?;
        quality_work_from_workspace(actor, &data, source_access, &same_person)
    })
}

pub fn quality_detail<'a, R: QualityReadRepository>(
    actor: &'a QualityActor,
    id: &'a str,
    repository: &'a mut R,
) -> QualityFuture<'a, QualityDetail> {
    quality_detail_with_same_person(actor, id, repository, move |user: &str| actor.user_id.as_str() == user)
}

/// The predicate must be bound to retained Identity facts in the caller's unit.
pub fn quality_detail_with_same_person<'a, R: QualityReadRepository, P: Fn(&str) -> bool + Send + Sync + 'a>(
    actor: &'a QualityActor,
    id: &'a str,
    repository: &'a mut R,
    same_person: P,
) -> QualityFuture<'a, QualityDetail> {
    Box::pin(async move {
        require_read(actor)?;
        let id = RecordId::new(id)?.as_str().to_owned();
        let data = repository
            .detail(&actor.company_id, actor.branch_id.as_ref(), &id)
            .await?
            .ok_or_else(hold_not_found)?;
        let actor_facts = crate::domain::quality::QualityActorFacts {
            user_id: actor.user_id.as_str().to_owned(),
            can_hold: actor.can("quality.hold"),
            can_inspect: actor.can("quality.inspect"),
            can_release: actor.can("quality.release"),
            company_scope: actor.branch_id.is_none(),
        };
        let decision = quality_decision_with_same_person(&data.hold.facts(), &actor_facts, &same_person);
        let next_action = next_action(data.hold.status, data.hold.last_result, decision);
        Ok(QualityDetail {
            hold: QualityHoldView {
                hold: data.hold,
                product: data.product,
                decision,
                next_action,
            },
            inspections: data.inspections,
            measurements: data.measurements,
            cancellations: data.cancellations,
            dispositions: data.dispositions,
            spec_metrics: data.spec_metrics,
            alerts: data.alerts,
        })
    })
}

pub fn cancel_quality_hold<'a, R: QualityCancellationRepository>(
    actor: &'a QualityActor,
    command: QualityCancellationCommand,
    repository: &'a mut R,
    clock: &'a (dyn Clock + Sync),
) -> QualityFuture<'a, QualityCancellationReceipt> {
    Box::pin(async move {
        require_read(actor)?;
        if !actor.can(command.action.permission()) {
            return Err(access_changed());
        }
        let reason = validate_reason(
            &command.reason,
            "QUALITY_CANCELLATION_REASON",
            "Enter a cancellation reason between 3 and 2000 characters.",
        )?;
        let command = QualityCancellationCommand { reason, ..command };
        repository
            .cancel(
                &command,
                &actor.company_id,
                actor.branch_id.as_ref(),
                &actor.user_id,
                clock.now().get(),
            )
            .await
    })
}


